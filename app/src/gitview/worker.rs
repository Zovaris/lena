//! The git view's worker thread: it owns every `git` and `gh` run, so the UI thread never waits
//! on one. It reads the status when asked and whenever the index, HEAD or the work tree change
//! (the index and HEAD by their modification time, checked often; the work tree by a full
//! status, less often), the diff of the file the view shows, and does what the view asks.
//! Pushes and pulls get a thread of their own so a slow remote holds nothing up.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime};

use rune::Waker;

use super::gh::{self, Act, Detail, Gh, Lists};
use super::git::{self, Changed, Commit, Diff, File, Op, Status};
use crate::pr::{Pr, Prs};

/// How often the worker looks at the index and HEAD.
const TICK: Duration = Duration::from_millis(400);
/// How often it reads the whole status, for edits in the work tree.
const FULL: Duration = Duration::from_secs(2);

/// What the view asks the worker for.
#[derive(Debug)]
pub enum Ask {
    Refresh,
    /// Looks again for `git`, the repository and `gh`, as "Check again" asks.
    Recheck,
    /// The diffs of these files, sent again after every change until others are asked for.
    Diff(Vec<File>),
    /// The files a commit changed.
    Show(String),
    /// The pull request lists, then the detail of one.
    Prs,
    PrDetail(u32),
    Pr(Act),
    Do(Op),
}

/// Whether there is anything for the view to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Health {
    #[default]
    Loading,
    Ready,
    NotRepo,
    NoGit,
}

/// What the worker tells the view.
#[derive(Debug)]
pub enum News {
    Status {
        status: Status,
        last: String,
        worktree: Option<String>,
    },
    Diff(File, Diff),
    Health(Health),
    Log(Vec<Commit>),
    Shown(String, Vec<Changed>),
    Gh(Gh),
    Prs(Result<Lists, Gh>),
    PrDetail(u32, Option<Box<Detail>>),
    Pr(Option<Pr>),
    /// An operation ended: what to say, and whether it worked.
    Done(String, bool),
    /// A push or pull started or ended.
    Busy(Option<&'static str>),
}

/// The view's end of the worker.
pub struct Link {
    pub ask: Sender<Ask>,
    pub news: Receiver<News>,
}

/// Starts the worker for the repository at `root`; it ends when the view drops its [`Link`].
pub fn start(root: PathBuf, wake: Waker) -> Link {
    let (ask, asks) = channel();
    let (tell, news) = channel();
    let again = ask.clone();
    std::thread::Builder::new()
        .name("git-view".into())
        .spawn(move || Worker::new(root, tell, wake, again).run(asks))
        .ok();
    Link { ask, news }
}

struct Worker {
    root: PathBuf,
    tell: Sender<News>,
    wake: Waker,
    /// The worker's own inbox, for a push or pull to ask for a refresh when it ends.
    again: Sender<Ask>,
    git_dir: Option<PathBuf>,
    worktree: Option<String>,
    /// The modification times last seen of the index and HEAD.
    stamps: (Option<SystemTime>, Option<SystemTime>),
    last_full: Option<Instant>,
    sent: Option<(Status, String)>,
    shown: Vec<File>,
    health: Health,
    prs: Prs,
    pr: Option<Pr>,
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

impl Worker {
    fn new(root: PathBuf, tell: Sender<News>, wake: Waker, again: Sender<Ask>) -> Self {
        let (git_dir, worktree) = git::dirs(&root).map_or((None, None), |(d, w)| (Some(d), w));
        Worker {
            root,
            tell,
            wake,
            again,
            git_dir,
            worktree,
            stamps: (None, None),
            last_full: None,
            sent: None,
            shown: Vec::new(),
            health: Health::Loading,
            prs: Prs::default(),
            pr: None,
        }
    }

    fn send(&self, news: News) -> bool {
        let ok = self.tell.send(news).is_ok();
        (self.wake)();
        ok
    }

    fn run(mut self, asks: Receiver<Ask>) {
        self.check();
        loop {
            match asks.recv_timeout(TICK) {
                Ok(Ask::Refresh) if self.health == Health::Ready => self.refresh(true),
                Ok(Ask::Refresh | Ask::Recheck) => self.check(),
                Ok(Ask::Diff(files)) => {
                    self.shown = files;
                    self.send_diff();
                }
                Ok(Ask::Show(hash)) => {
                    let files = git::show(&self.root, &hash);
                    self.send(News::Shown(hash, files));
                }
                Ok(Ask::Prs) => self.off_thread(|root| News::Prs(gh::lists(root))),
                Ok(Ask::PrDetail(n)) => {
                    self.off_thread(move |root| News::PrDetail(n, gh::detail(root, n).map(Box::new)))
                }
                Ok(Ask::Pr(act)) => {
                    let again = self.again.clone();
                    self.off_thread(move |root| {
                        let (text, ok) = act.perform(root);
                        let _ = again.send(Ask::Prs);
                        let _ = again.send(Ask::Refresh);
                        News::Done(text, ok)
                    });
                }
                Ok(Ask::Do(op)) => self.perform(op),
                Err(RecvTimeoutError::Timeout) if self.health == Health::Ready => self.tick(),
                Err(RecvTimeoutError::Timeout) => {
                    // Follow a `git init` run beside the view.
                    if self.health == Health::NotRepo && self.last_full.is_none_or(|t| t.elapsed() >= FULL) {
                        self.check();
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Runs `f` on a thread of its own, so `gh` and the network never hold up the status.
    fn off_thread(&self, f: impl FnOnce(&Path) -> News + Send + 'static) {
        let (root, tell, wake) = (self.root.clone(), self.tell.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let _ = tell.send(f(&root));
            wake();
        });
    }

    /// Looks for `git` and the repository, and asks after `gh` in the background.
    fn check(&mut self) {
        self.last_full = Some(Instant::now());
        let health = if !git::available() {
            Health::NoGit
        } else if !git::in_repo(&self.root) {
            Health::NotRepo
        } else {
            Health::Ready
        };
        if health == Health::Ready && self.health != Health::Ready {
            let (git_dir, worktree) = git::dirs(&self.root).map_or((None, None), |(d, w)| (Some(d), w));
            self.git_dir = git_dir;
            self.worktree = worktree;
        }
        self.health = health;
        self.send(News::Health(health));
        self.off_thread(|root| News::Gh(gh::probe(root)));
        if health == Health::Ready {
            self.refresh(true);
        }
    }

    /// Refreshes when the index or HEAD changed, or the last full read is old; and keeps the
    /// pull request fresh.
    fn tick(&mut self) {
        let stamps = self
            .git_dir
            .as_ref()
            .map_or((None, None), |d| (mtime(&d.join("index")), mtime(&d.join("HEAD"))));
        let stale = self.last_full.is_none_or(|t| t.elapsed() >= FULL);
        if stamps != self.stamps || stale {
            self.refresh(false);
        }
        self.check_pr();
    }

    /// Reads the status and sends it when it changed (or always with `force`), with the shown
    /// file's diff.
    fn refresh(&mut self, force: bool) {
        if let Some(d) = &self.git_dir {
            self.stamps = (mtime(&d.join("index")), mtime(&d.join("HEAD")));
        }
        self.last_full = Some(Instant::now());
        let Ok(mut status) = git::status(&self.root) else {
            return;
        };
        git::count_lines(&self.root, &mut status);
        let last = git::last_subject(&self.root);
        let same = self.sent.as_ref().is_some_and(|(s, l)| *s == status && *l == last);
        if same && !force {
            // The same files may still have new edits.
            self.send_diff();
            return;
        }
        let head_moved = self
            .sent
            .as_ref()
            .is_none_or(|(s, _)| s.oid != status.oid || s.branch != status.branch);
        self.sent = Some((status.clone(), last.clone()));
        if force || head_moved {
            self.send(News::Log(git::log(&self.root, 50)));
        }
        self.send(News::Status {
            status,
            last,
            worktree: self.worktree.clone(),
        });
        self.send_diff();
        self.check_pr();
    }

    fn send_diff(&self) {
        for file in &self.shown {
            let diff = git::diff(&self.root, file);
            self.send(News::Diff(file.clone(), diff));
        }
    }

    /// Asks `gh` about the branch's pull request, through the same cache the status bar uses.
    fn check_pr(&mut self) {
        let Some(branch) = self.sent.as_ref().and_then(|(s, _)| s.branch.clone()) else {
            return;
        };
        let key = [(self.root.clone(), branch.clone())];
        self.prs.refresh(&key);
        let pr = self.prs.get(&self.root, &branch);
        if pr != self.pr {
            self.pr = pr;
            self.send(News::Pr(pr));
        }
    }

    fn perform(&mut self, op: Op) {
        if op.slow() {
            let (root, tell, wake, again) = (
                self.root.clone(),
                self.tell.clone(),
                self.wake.clone(),
                self.again.clone(),
            );
            let what = if op == Op::Push { "Pushing" } else { "Pulling" };
            self.send(News::Busy(Some(what)));
            std::thread::spawn(move || {
                let result = git::perform(&root, &op);
                let _ = tell.send(News::Busy(None));
                let _ = tell.send(outcome(&op, result));
                let _ = again.send(Ask::Refresh);
                wake();
            });
            return;
        }
        let result = git::perform(&self.root, &op);
        let ok = result.is_ok();
        self.send(outcome(&op, result));
        if ok {
            self.refresh(true);
        }
    }
}

fn outcome(op: &Op, result: Result<String, String>) -> News {
    match result {
        Ok(_) => News::Done(op.done(), true),
        Err(e) => News::Done(e, false),
    }
}
