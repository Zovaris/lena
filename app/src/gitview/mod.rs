//! The git view: a native panel, opened as a pane like the tool panels, with three views on
//! `1` `2` `3`. Changes lists the work tree's changes (staged, then changed and untracked),
//! shows their diffs, stages and unstages files, hunks and single lines, discards with a
//! confirmation, commits (or amends), and pushes and pulls in the background. It has two
//! layouts, toggled with `L` or the caption's button and remembered: a file list beside the
//! selected file's diff, or one stream of foldable files. In a narrow pane the list and what it
//! opens take turns: Return opens the selected one and Escape goes back. History lists the recent commits with
//! the selected one's files, and Pull requests reads `gh`. When `git` or `gh` is missing, or the
//! folder is not a repository, the view says so with the command that fixes it. Keyboard
//! first: `?` lists the keys. All git and `gh` work happens off the UI thread, in [`worker`];
//! the view only sends it requests and draws what comes back.

mod actions;
pub use actions::serve;
mod glyphs;
mod keys;
pub mod look;
pub mod ops;
mod prs;
mod rows;
#[cfg(any(test, feature = "tooling"))]
mod samples;
pub(crate) mod states;
mod stream;
mod view;
pub mod wrap;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use rune::{TextEdit, Waker};

pub use ops::{gh, git, worker};
pub use rows::{pairs, rows};
#[cfg(feature = "tooling")]
pub use samples::long_diff;
#[cfg(any(test, feature = "tooling"))]
pub use samples::{sample, scene};
#[cfg(test)]
pub use view::KEYS as KEY_ROW;
pub use view::{caption, view};
pub use worker::Health;

use gh::{Act, Detail, Gh, Lists};
use git::{Changed, Diff, File, Kind, Op, Section, Status, Way};
use stream::SRow;
use worker::{Ask, Link, News};
use wrap::{Rows, Top};

use crate::pr::Pr;

/// How long a toast stays.
const TOAST: Duration = Duration::from_secs(4);

/// Which half has the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Focus {
    #[default]
    Files,
    Diff,
}

/// The three views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Changes,
    History,
    Prs,
}

/// How Changes is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    /// The file list beside the selected file's diff.
    #[default]
    List,
    /// One stream of every file, each folding under its header.
    Stream,
}

impl Layout {
    fn name(self) -> &'static str {
        match self {
            Layout::List => "list",
            Layout::Stream => "stream",
        }
    }

    /// The layout saved last, read from the view's own small file next to the config.
    pub fn saved() -> Layout {
        let text = layout_file().and_then(|p| std::fs::read_to_string(p).ok());
        parse_layout(text.as_deref().unwrap_or(""))
    }

    fn save(self) {
        if let Some(path) = layout_file() {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(path, format!("layout = {}\n", self.name()));
        }
    }
}

/// Where the layout is remembered: `git-view` beside the config file.
fn layout_file() -> Option<PathBuf> {
    crate::settings::path().and_then(|p| p.parent().map(|d| d.join("git-view")))
}

fn parse_layout(text: &str) -> Layout {
    let stream = text
        .lines()
        .filter_map(|l| l.split_once('='))
        .any(|(k, v)| k.trim() == "layout" && v.trim() == "stream");
    if stream { Layout::Stream } else { Layout::List }
}

/// One row of the diff as drawn unified: a hunk's header, or one of its lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub hunk: usize,
    pub line: Option<usize>,
}

/// One row of the diff side by side: the old line on the left, the new on the right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pair {
    pub hunk: usize,
    /// `None` on both for the hunk's header.
    pub left: Option<usize>,
    pub right: Option<usize>,
    pub header: bool,
}

/// The room the diff in sight was last drawn in, which is what its rows wrap to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sight {
    /// Points a line's text gets, on each side when `split`.
    pub text_w: f32,
    /// The height the rows scroll in.
    pub h: f32,
    /// Whether the diff is drawn side by side.
    pub split: bool,
}

impl Sight {
    /// Half the lines that fit, for the keys that move by half a page.
    fn half_page(self) -> isize {
        ((self.h / look::LINE / 2.0) as isize).max(1)
    }
}

/// The commit message being written: Rune's text model, so the caret, selection, word moves
/// and deletes, undo and paste behave as in any macOS field. The first line is the summary,
/// the rest the description.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Commit {
    pub edit: TextEdit,
    pub amend: bool,
}

impl Commit {
    pub fn message(&self) -> &str {
        &self.edit.text
    }

    /// Puts `text` in the box with the caret at its end.
    fn set(&mut self, text: String) {
        self.edit.replace_text(text);
        self.edit.set_caret(self.edit.text.len());
    }
}

/// How long a commit's first line should be: it reads best within the first, and tools cut it
/// past the second.
pub const SUBJECT_SOFT: usize = 50;
pub const SUBJECT_HARD: usize = 72;

/// A change waiting for "y" before it throws work away or merges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirm {
    pub question: String,
    pub what: Confirmed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirmed {
    Git(Op),
    Pr(Act),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub text: String,
    pub ok: bool,
    pub at: Instant,
}

/// The identity of a file in its list, which stays while its counts change.
pub type FileKey = (Section, String);

fn key_of(f: &File) -> FileKey {
    (f.section, f.path.clone())
}

/// The state of one git view.
pub struct View {
    link: Option<Link>,
    /// The folder the view was opened at.
    pub root: Option<PathBuf>,
    /// Whether Homebrew is installed, for the install commands that need it.
    pub brew: bool,
    /// Whether `git` runs and the folder is a repository.
    pub health: Health,
    /// Where `gh` stands, for the pull requests view.
    pub gh: Gh,
    pub mode: Mode,
    pub layout: Layout,
    /// Whether a status has come in.
    pub loaded: bool,
    pub status: Status,
    /// The subject of the last commit.
    pub last: String,
    pub worktree: Option<String>,
    pub pr: Option<Pr>,
    /// The selected file, an index into `status.files`.
    pub sel: usize,
    pub focus: Focus,
    /// Whether the view is too narrow for two columns and shows one at a time; the view sets it
    /// as it draws, for the keys and presses that move between the two.
    pub single: Cell<bool>,
    /// In one column, whether History or Pull requests shows the selected one instead of its
    /// list; Changes goes by `focus`.
    pub opened: bool,
    /// The diff shown and the file it is of.
    pub diff: Option<(File, Diff)>,
    /// Every diff in hand, for the stream.
    pub diffs: HashMap<FileKey, Diff>,
    pub rows: Vec<Row>,
    pub pairs: Vec<Pair>,
    /// Each hunk's rows: its header's, then each line's (`usize::MAX` for a "no newline" mark),
    /// so a side-by-side row finds its unified row at once.
    index: Vec<Vec<usize>>,
    /// The diff row under the cursor, and where a line range started (`v`).
    pub cursor: usize,
    pub anchor: Option<usize>,
    /// Side by side asked for; drawn when the diff is wide enough.
    pub split: bool,
    /// The stream's rows, its cursor and line range, and the files folded or opened by hand
    /// (staged files start folded, the others open).
    pub stream: Vec<SRow>,
    pub s_cursor: usize,
    pub s_anchor: Option<usize>,
    pub toggled: HashSet<FileKey>,
    pub s_top: Cell<Top>,
    /// The recent commits, the one selected in History, and the files of the one shown.
    pub log: Vec<git::Commit>,
    pub log_sel: usize,
    pub shown: Option<(String, Vec<Changed>)>,
    pub shown_top: Cell<Top>,
    /// The pull requests, the one selected and its detail.
    pub prs: Option<Lists>,
    pub pr_sel: usize,
    pub detail: Option<Box<Detail>>,
    /// The detail of the branch's own pull request, for the caption's check count.
    pub own: Option<Box<Detail>>,
    /// The commit box while it is being edited, and what it held when it was left.
    pub commit: Option<Commit>,
    pub draft: Commit,
    pub confirm: Option<Confirm>,
    pub toast: Option<Toast>,
    pub help: bool,
    /// "Pushing" or "Pulling" while one runs.
    pub busy: Option<&'static str>,
    /// A command to run in a new pane, and text to copy, for the app to take.
    pub run: Option<String>,
    pub copy: Option<String>,
    /// The first file row and the first place in the diff drawn, how many files fit and the room
    /// the diff has; the view keeps them so the cursor stays in sight, and the keys page by them.
    pub files_top: Cell<usize>,
    pub diff_top: Cell<Top>,
    pub files_fit: Cell<usize>,
    pub sight: Cell<Sight>,
    /// Whether the diff follows the cursor; the wheel scrolls it freely until the next key.
    pub follow: Cell<bool>,
    /// Whether the file list keeps the selected file in sight; the wheel scrolls it freely
    /// until the next key or selection.
    pub files_follow: Cell<bool>,
    /// Wheel travel in points not yet turned into whole rows.
    pub wheel: f32,
    /// The clock, in seconds since the epoch, that ages are counted from; fixed in scenes.
    pub now: Option<i64>,
}

impl View {
    /// A view with no worker, for scenes and tests.
    pub fn new() -> Self {
        View {
            link: None,
            root: None,
            brew: true,
            health: Health::Loading,
            gh: Gh::Unknown,
            mode: Mode::Changes,
            layout: Layout::List,
            loaded: false,
            status: Status::default(),
            last: String::new(),
            worktree: None,
            pr: None,
            sel: 0,
            focus: Focus::Files,
            single: Cell::new(false),
            opened: false,
            diff: None,
            diffs: HashMap::new(),
            rows: Vec::new(),
            pairs: Vec::new(),
            index: Vec::new(),
            cursor: 0,
            anchor: None,
            split: false,
            stream: Vec::new(),
            s_cursor: 0,
            s_anchor: None,
            toggled: HashSet::new(),
            s_top: Cell::default(),
            log: Vec::new(),
            log_sel: 0,
            shown: None,
            shown_top: Cell::default(),
            prs: None,
            pr_sel: 0,
            detail: None,
            own: None,
            commit: None,
            draft: Commit::default(),
            confirm: None,
            toast: None,
            help: false,
            busy: None,
            run: None,
            copy: None,
            files_top: Cell::new(0),
            diff_top: Cell::default(),
            files_fit: Cell::new(20),
            sight: Cell::new(Sight {
                text_w: f32::INFINITY,
                h: 30.0 * look::LINE,
                split: false,
            }),
            follow: Cell::new(true),
            files_follow: Cell::new(true),
            wheel: 0.0,
            now: None,
        }
    }

    /// A view with its worker running, in the layout the user chose last.
    pub fn start(root: PathBuf, wake: Waker) -> Self {
        View {
            link: Some(worker::start(root.clone(), wake)),
            root: Some(root),
            brew: git::which("brew").is_some()
                || ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
                    .iter()
                    .any(|p| std::path::Path::new(p).is_file()),
            layout: Layout::saved(),
            ..View::new()
        }
    }

    /// Seconds since the epoch.
    pub fn now(&self) -> i64 {
        self.now.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64)
        })
    }

    fn ask(&self, ask: Ask) {
        if let Some(link) = &self.link {
            let _ = link.ask.send(ask);
        }
    }

    /// How long until the toast goes, for the poll to wake then.
    pub fn toast_due(&self) -> Option<Duration> {
        self.toast.as_ref().map(|t| TOAST.saturating_sub(t.at.elapsed()))
    }

    /// Takes in what the worker sent; true when anything changed. Also drops an old toast.
    pub fn pump(&mut self) -> bool {
        let mut changed = false;
        while let Some(news) = self.link.as_ref().and_then(|l| l.news.try_recv().ok()) {
            self.take(news);
            changed = true;
        }
        if self.toast.as_ref().is_some_and(|t| t.at.elapsed() >= TOAST) {
            self.toast = None;
            changed = true;
        }
        changed
    }

    /// Takes in one piece of news.
    pub fn take(&mut self, news: News) {
        match news {
            News::Status { status, last, worktree } => self.set_status(status, last, worktree),
            News::Diff(file, diff) => {
                if self.file().map(key_of) == Some(key_of(&file)) {
                    self.set_diff(file.clone(), diff.clone());
                }
                self.diffs.insert(key_of(&file), diff);
                self.rebuild_stream();
            }
            News::Health(health) => {
                self.health = health;
                if health != Health::Ready {
                    self.loaded = false;
                }
            }
            News::Log(log) => self.set_log(log),
            News::Shown(hash, files) => self.shown = Some((hash, files)),
            News::Gh(gh) => {
                self.gh = gh;
                if gh == Gh::Ready && self.mode == Mode::Prs && self.prs.is_none() {
                    self.ask(Ask::Prs);
                }
            }
            News::Prs(Ok(lists)) => self.set_prs(lists),
            News::Prs(Err(gh)) => self.gh = gh,
            News::PrDetail(n, detail) => {
                if self.pr.is_some_and(|p| p.number == n) {
                    self.own = detail.clone();
                }
                if self.selected_pr() == Some(n) {
                    self.detail = detail;
                }
            }
            News::Pr(pr) => {
                if pr.map(|p| p.number) != self.pr.map(|p| p.number) {
                    self.own = None;
                }
                self.pr = pr;
                if let Some(pr) = pr {
                    self.ask(Ask::PrDetail(pr.number));
                }
            }
            News::Done(text, ok) => self.say(text, ok),
            News::Busy(busy) => self.busy = busy,
        }
    }

    fn say(&mut self, text: impl Into<String>, ok: bool) {
        self.toast = Some(Toast {
            text: text.into(),
            ok,
            at: Instant::now(),
        });
    }

    /// Takes a new status, keeping the same file selected when it is still listed, else the
    /// one at the same place.
    pub fn set_status(&mut self, status: Status, last: String, worktree: Option<String>) {
        let before = self.file().map(key_of);
        self.status = status;
        self.last = last;
        self.worktree = worktree;
        self.loaded = true;
        self.health = Health::Ready;
        if let Some(at) = before
            .as_ref()
            .and_then(|(s, p)| self.status.files.iter().position(|f| f.section == *s && f.path == *p))
        {
            self.sel = at;
        } else {
            // The file moved to another list: follow it there.
            let moved = before
                .as_ref()
                .and_then(|(_, p)| self.status.files.iter().position(|f| f.path == *p));
            self.sel = moved.unwrap_or(self.sel).min(self.status.files.len().saturating_sub(1));
        }
        let keys: HashSet<FileKey> = self.status.files.iter().map(key_of).collect();
        self.diffs.retain(|k, _| keys.contains(k));
        if self.file().map(key_of) != before {
            self.select(self.sel);
        } else {
            self.ask_diffs();
        }
        self.rebuild_stream();
    }

    /// Takes the recent commits; with a clean tree, shows the last one's files.
    pub fn set_log(&mut self, log: Vec<git::Commit>) {
        let sel = self.log.get(self.log_sel).map(|c| c.hash.clone());
        self.log = log;
        self.log_sel = sel.and_then(|h| self.log.iter().position(|c| c.hash == h)).unwrap_or(0);
        self.show_commit();
    }

    /// Asks for the files of the commit History shows, or of the last one when the tree is
    /// clean.
    fn show_commit(&mut self) {
        let at = if self.mode == Mode::History { self.log_sel } else { 0 };
        let Some(hash) = self.log.get(at).map(|c| c.hash.clone()) else {
            return;
        };
        if self.shown.as_ref().is_none_or(|(h, _)| *h != hash) {
            self.shown_top.set(Top::default());
            self.ask(Ask::Show(hash));
        }
    }

    pub fn set_prs(&mut self, lists: Lists) {
        let sel = self.selected_pr();
        self.gh = Gh::Ready;
        self.prs = Some(lists);
        let all = self.prs.as_ref().map(Lists::all).unwrap_or_default();
        self.pr_sel = sel.and_then(|n| all.iter().position(|i| i.number == n)).unwrap_or(0);
        if let Some(n) = self.selected_pr()
            && self.detail.as_ref().is_none_or(|d| d.number != n)
        {
            self.ask(Ask::PrDetail(n));
        }
    }

    /// The number of the pull request selected in the list.
    pub fn selected_pr(&self) -> Option<u32> {
        self.prs.as_ref()?.all().get(self.pr_sel).map(|i| i.number)
    }

    /// Takes the diff of the file shown, keeping the cursor where it was as far as it can.
    pub fn set_diff(&mut self, file: File, diff: Diff) {
        let same = self.diff.as_ref().is_some_and(|(f, _)| key_of(f) == key_of(&file));
        self.rows = rows(&diff);
        self.pairs = pairs(&diff);
        self.index = vec![Vec::new(); diff.hunks.len()];
        for (i, r) in self.rows.iter().enumerate() {
            let at = &mut self.index[r.hunk];
            match r.line {
                None => at.push(i),
                Some(l) => {
                    at.resize(l + 1, usize::MAX);
                    at.push(i);
                }
            }
        }
        self.diffs.insert(key_of(&file), diff.clone());
        self.diff = Some((file, diff));
        if !same {
            self.cursor = self.first_change();
            self.diff_top.set(Top::default());
            self.anchor = None;
        }
        self.cursor = self.cursor.min(self.rows.len().saturating_sub(1));
    }

    /// The unified row of hunk `h`'s line `line`, or of its header.
    pub fn row_of(&self, h: usize, line: Option<usize>) -> Option<usize> {
        let at = self.index.get(h)?;
        at.get(line.map_or(0, |l| l + 1)).copied().filter(|&r| r != usize::MAX)
    }

    pub fn file(&self) -> Option<&File> {
        self.status.files.get(self.sel)
    }

    /// Asks for the diffs the layout shows: the selected file's, or every open file's in the
    /// stream (the first hundred, so a huge change set never floods the worker).
    fn ask_diffs(&self) {
        let files: Vec<File> = match self.layout {
            Layout::List => self.file().cloned().into_iter().collect(),
            Layout::Stream => self
                .status
                .files
                .iter()
                .filter(|f| self.open(f))
                .take(100)
                .cloned()
                .collect(),
        };
        self.ask(Ask::Diff(files));
    }

    /// Selects file `i` and asks for its diff.
    fn select(&mut self, i: usize) {
        self.sel = i.min(self.status.files.len().saturating_sub(1));
        let file = self.file().cloned();
        if self.diff.as_ref().map(|(f, _)| key_of(f)) != file.as_ref().map(key_of) {
            self.diff = None;
            self.rows.clear();
            self.pairs.clear();
            self.cursor = 0;
            self.anchor = None;
            if let Some(f) = &file
                && let Some(d) = self.diffs.get(&key_of(f)).cloned()
            {
                self.set_diff(f.clone(), d);
            }
        }
        self.follow.set(true);
        self.files_follow.set(true);
        self.ask_diffs();
    }
}

impl Default for View {
    fn default() -> Self {
        View::new()
    }
}

#[cfg(test)]
mod tests;
