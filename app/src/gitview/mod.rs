//! The git view: a native panel, opened as a pane like the tool panels, with three views on
//! `1` `2` `3`. Changes lists the work tree's changes (staged, then changed and untracked),
//! shows their diffs, stages and unstages files, hunks and single lines, discards with a
//! confirmation, commits (or amends), and pushes and pulls in the background. It has two
//! layouts, toggled with `L` or the caption's button and remembered: a file list beside the
//! selected file's diff, or one stream of foldable files. History lists the recent commits with
//! the selected one's files, and Pull requests reads `gh`. When `git` or `gh` is missing, or the
//! folder is not a repository, the view says so with the command that fixes it. Keyboard
//! first: `?` lists the keys. All git and `gh` work happens off the UI thread, in [`worker`];
//! the view only sends it requests and draws what comes back.

pub mod gh;
pub mod git;
mod glyphs;
mod look;
mod prs;
mod samples;
mod states;
mod stream;
mod view;
pub mod worker;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use rune::{Key, KeyEvent, TextEdit, Waker};

pub use samples::{sample, scene};
#[cfg(test)]
pub use view::KEYS as KEY_ROW;
pub use view::{caption, view};
pub use worker::Health;

use gh::{Act, Detail, Gh, Lists};
use git::{Changed, Diff, File, Kind, Op, Section, Status, Way};
use stream::SRow;
use worker::{Ask, Link, News};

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
    pub s_top: Cell<usize>,
    pub s_fit: Cell<usize>,
    /// The recent commits, the one selected in History, and the files of the one shown.
    pub log: Vec<git::Commit>,
    pub log_sel: usize,
    pub shown: Option<(String, Vec<Changed>)>,
    pub shown_top: Cell<usize>,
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
    /// The first file row and diff row drawn, and how many fit; the view keeps them so the
    /// cursor stays in sight, and the keys page by them.
    pub files_top: Cell<usize>,
    pub diff_top: Cell<usize>,
    pub files_fit: Cell<usize>,
    pub diff_fit: Cell<usize>,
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
            s_top: Cell::new(0),
            s_fit: Cell::new(30),
            log: Vec::new(),
            log_sel: 0,
            shown: None,
            shown_top: Cell::new(0),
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
            diff_top: Cell::new(0),
            files_fit: Cell::new(20),
            diff_fit: Cell::new(30),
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
            self.shown_top.set(0);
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
            self.diff_top.set(0);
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

    /// Selects a file from a click.
    pub fn click_file(&mut self, i: usize) {
        self.focus = Focus::Files;
        self.select(i);
    }

    /// Puts the cursor on a diff row from a click.
    pub fn click_row(&mut self, i: usize) {
        self.focus = Focus::Diff;
        self.cursor = i.min(self.rows.len().saturating_sub(1));
        self.anchor = None;
    }

    /// Scrolls the diff by `rows` from the wheel, leaving the cursor where it is.
    pub fn scroll(&mut self, rows: isize) {
        let len = if self.split { self.pairs.len() } else { self.rows.len() };
        let max = len.saturating_sub(self.diff_fit.get().max(1));
        let top = (self.diff_top.get() as isize + rows).clamp(0, max as isize);
        self.diff_top.set(top as usize);
        self.follow.set(false);
    }

    /// Scrolls the file list by `rows` (`lines` long, as drawn) from the wheel, leaving the
    /// selection where it is.
    pub fn scroll_files(&mut self, rows: isize, lines: usize) {
        let max = lines.saturating_sub(self.files_fit.get().max(1));
        let top = (self.files_top.get() as isize + rows).clamp(0, max as isize);
        self.files_top.set(top as usize);
        self.files_follow.set(false);
    }

    /// Scrolls the stream by `rows` from the wheel.
    pub fn scroll_stream(&mut self, rows: isize) {
        let max = self.stream.len().saturating_sub(self.s_fit.get().max(1));
        let top = (self.s_top.get() as isize + rows).clamp(0, max as isize);
        self.s_top.set(top as usize);
        self.follow.set(false);
    }

    fn first_change(&self) -> usize {
        let Some((_, diff)) = &self.diff else { return 0 };
        self.rows
            .iter()
            .position(|r| {
                r.line
                    .is_some_and(|l| diff.hunks[r.hunk].lines[l].kind != Kind::Context)
            })
            .unwrap_or(0)
    }

    /// The paths a file operation acts on: a rename's old path too, so both sides move.
    fn paths(file: &File) -> Vec<String> {
        let mut out = vec![file.path.clone()];
        out.extend(file.orig.clone());
        out
    }

    fn act(&mut self, op: Op) {
        if self.link.is_none() {
            // A scene or test: nothing to run, so say what would happen.
            self.say(op.done(), true);
            return;
        }
        self.ask(Ask::Do(op));
    }

    fn act_pr(&mut self, act: Act) {
        if self.link.is_none() {
            self.say(format!("{act:?}"), true);
            return;
        }
        self.ask(Ask::Pr(act));
    }

    /// Space on a file: stages it, or unstages it when staged.
    pub fn toggle_file(&mut self) {
        let Some(file) = self.file().cloned() else { return };
        self.toggle(&file);
    }

    fn toggle(&mut self, file: &File) {
        let op = match file.section {
            Section::Staged => Op::Unstage(Self::paths(file)),
            _ => Op::Stage(Self::paths(file)),
        };
        self.act(op);
    }

    /// `a`: stages everything, or unstages everything when nothing is left to stage.
    pub fn toggle_all(&mut self) {
        let unstaged = self.status.files.iter().any(|f| f.section != Section::Staged);
        self.stage_all(unstaged);
    }

    /// Stages every change, or unstages every staged one.
    pub fn stage_all(&mut self, stage: bool) {
        let all = vec![".".to_string()];
        self.act(if stage { Op::Stage(all) } else { Op::Unstage(all) });
    }

    /// The lines of the hunk under the cursor that the next stage acts on: the range from the
    /// anchor, or the cursor's line; `None` for the whole hunk (the cursor on its header).
    fn picked(&self) -> Option<(usize, Option<Vec<usize>>)> {
        let row = *self.rows.get(self.cursor)?;
        let Some(line) = row.line else {
            return Some((row.hunk, None));
        };
        let (a, b) = match self.anchor {
            Some(anchor) => (anchor.min(self.cursor), anchor.max(self.cursor)),
            None => (self.cursor, self.cursor),
        };
        let lines: Vec<usize> = self.rows[a..=b]
            .iter()
            .filter(|r| r.hunk == row.hunk)
            .filter_map(|r| r.line)
            .collect();
        Some((row.hunk, Some(if lines.is_empty() { vec![line] } else { lines })))
    }

    /// How many lines the range picks, for the hunk header's "3 lines selected".
    pub fn picked_lines(&self) -> usize {
        match self.layout {
            Layout::List if self.anchor.is_some() => self.picked().and_then(|(_, l)| l).map_or(0, |l| l.len()),
            Layout::Stream if self.s_anchor.is_some() => {
                self.stream_picked().and_then(|(.., l)| l).map_or(0, |l| l.len())
            }
            _ => 0,
        }
    }

    /// Space in the diff: stages (or unstages, in the staged list) the picked lines; `whole`
    /// takes the cursor's whole hunk.
    pub fn toggle_lines(&mut self, whole: bool) {
        let (Some((file, diff)), Some((hunk, lines))) = (self.diff.clone(), self.picked()) else {
            return;
        };
        self.anchor = None;
        self.stage_pick(&file, &diff, hunk, if whole { None } else { lines });
    }

    /// Stages (or unstages, in the staged list) `lines` of hunk `hunk` of `file`, or the
    /// whole hunk.
    fn stage_pick(&mut self, file: &File, diff: &Diff, hunk: usize, lines: Option<Vec<usize>>) {
        let op = match file.section {
            // Git applies a patch only to a file it knows: an untracked one is added with
            // intent to add first, so a line or a hunk of it can be staged.
            Section::Untracked if lines.is_some() || diff.hunks.len() > 1 => {
                let Some(patch) = git::patch(diff, hunk, lines.as_deref(), Way::Forward) else {
                    self.say("Nothing to stage on this line", false);
                    return;
                };
                Op::StageNew {
                    path: file.path.clone(),
                    patch,
                }
            }
            Section::Untracked => Op::Stage(vec![file.path.clone()]),
            section => {
                let way = if section == Section::Staged {
                    Way::Reverse
                } else {
                    Way::Forward
                };
                let Some(patch) = git::patch(diff, hunk, lines.as_deref(), way) else {
                    self.say("Nothing to stage on this line", false);
                    return;
                };
                Op::Apply {
                    patch,
                    cached: true,
                    way,
                }
            }
        };
        self.act(op);
    }

    /// `d` or `x`: asks before throwing away the selected file's changes, or, in the diff, the
    /// picked lines.
    pub fn discard(&mut self) {
        if self.layout == Layout::Stream {
            return self.discard_stream();
        }
        let Some(file) = self.file().cloned() else { return };
        let lines = (self.focus == Focus::Diff).then(|| self.picked()).flatten();
        let diff = self.diff.as_ref().map(|(_, d)| d.clone());
        self.ask_discard(&file, diff.as_ref(), lines);
    }

    fn ask_discard(&mut self, file: &File, diff: Option<&Diff>, lines: Option<(usize, Option<Vec<usize>>)>) {
        if file.section == Section::Staged {
            self.say("Unstage it first to discard it", false);
            return;
        }
        let untracked = file.section == Section::Untracked;
        let lines = lines.filter(|_| !untracked);
        let confirm = match (lines, diff) {
            (Some((hunk, lines)), Some(diff)) => {
                let Some(patch) = git::patch(diff, hunk, lines.as_deref(), Way::Reverse) else {
                    return;
                };
                Confirm {
                    question: format!(
                        "Discard the {} in {}?",
                        if lines.is_some() { "selected lines" } else { "hunk" },
                        file.path
                    ),
                    what: Confirmed::Git(Op::Apply {
                        patch,
                        cached: false,
                        way: Way::Reverse,
                    }),
                }
            }
            _ => Confirm {
                question: if untracked {
                    format!("Delete {}?", file.path)
                } else {
                    format!("Discard all changes to {}?", file.path)
                },
                what: Confirmed::Git(Op::Discard {
                    path: file.path.clone(),
                    untracked,
                }),
            },
        };
        self.confirm = Some(confirm);
    }

    /// Runs what a confirmation asked about.
    pub fn confirmed(&mut self, what: Confirmed) {
        match what {
            Confirmed::Git(op) => self.act(op),
            Confirmed::Pr(act) => self.act_pr(act),
        }
    }

    /// Opens the commit box, with what was written in it before.
    pub fn open_commit(&mut self) {
        if self.commit.is_none() {
            self.commit = Some(std::mem::take(&mut self.draft));
        }
    }

    /// Leaves the commit box, keeping what it holds.
    pub fn close_commit(&mut self) {
        if let Some(c) = self.commit.take() {
            self.draft = c;
        }
    }

    /// Commits with the message written; amending with an empty one keeps the last message.
    pub fn send_commit(&mut self) {
        let commit = self.commit.take().unwrap_or_else(|| std::mem::take(&mut self.draft));
        let staged = self.status.count(Section::Staged) > 0;
        if !commit.amend && !staged {
            self.say("Nothing staged to commit", false);
            self.commit = Some(commit);
            return;
        }
        if !commit.amend && commit.message().trim().is_empty() {
            self.say("Write a commit message first", false);
            self.commit = Some(commit);
            return;
        }
        self.act(Op::Commit {
            message: commit.message().trim().to_string(),
            amend: commit.amend,
        });
    }

    /// Flips the amend switch; amending with no message yet starts from the last one.
    pub fn toggle_amend(&mut self) {
        let last = self.last.clone();
        let Some(commit) = &mut self.commit else { return };
        commit.amend = !commit.amend;
        if commit.amend && commit.message().is_empty() {
            commit.set(last);
        }
    }

    /// Text pasted or composed while the commit box is open, in place of the selection.
    pub fn type_text(&mut self, text: &str) {
        if let Some(commit) = &mut self.commit {
            let clean: String = text.chars().filter(|c| *c == '\n' || !c.is_control()).collect();
            commit.edit.insert(&clean);
        }
    }

    pub fn push(&mut self) {
        if self.busy.is_none() {
            self.act(Op::Push);
        }
    }

    pub fn pull(&mut self) {
        if self.busy.is_none() {
            self.act(Op::Pull);
        }
    }

    /// Switches to `mode`, asking for what it shows.
    pub fn set_mode(&mut self, mode: Mode) {
        self.close_commit();
        self.mode = mode;
        match mode {
            Mode::Changes => self.show_commit(),
            Mode::History => self.show_commit(),
            Mode::Prs if self.gh == Gh::Ready || self.gh == Gh::Unknown => self.ask(Ask::Prs),
            Mode::Prs => {}
        }
    }

    /// Switches between the list and the stream, and remembers the choice.
    pub fn toggle_layout(&mut self) {
        self.layout = match self.layout {
            Layout::List => Layout::Stream,
            Layout::Stream => Layout::List,
        };
        if self.link.is_some() {
            self.layout.save();
        }
        self.ask_diffs();
        self.rebuild_stream();
    }

    /// Looks again for `git`, the repository and `gh`.
    pub fn recheck(&mut self) {
        self.ask(Ask::Recheck);
        if self.mode == Mode::Prs {
            self.ask(Ask::Prs);
        }
    }

    /// Asks the app to run `command` in a new pane beside the view.
    pub fn run_in_pane(&mut self, command: impl Into<String>) {
        self.run = Some(command.into());
    }

    fn move_file(&mut self, by: isize) {
        let n = self.status.files.len();
        if n == 0 {
            return;
        }
        let to = (self.sel as isize + by).clamp(0, n as isize - 1) as usize;
        if to != self.sel {
            self.select(to);
        }
    }

    fn move_cursor(&mut self, by: isize) {
        let n = self.rows.len();
        if n > 0 {
            self.cursor = (self.cursor as isize + by).clamp(0, n as isize - 1) as usize;
        }
    }

    /// Moves to the next (or previous) hunk's header.
    fn jump_hunk(&mut self, forward: bool) {
        let at = self.rows.get(self.cursor).map_or(0, |r| r.hunk);
        let target = if forward { at + 1 } else { at.saturating_sub(1) };
        let header = if !forward && self.rows.get(self.cursor).is_some_and(|r| r.line.is_some()) {
            at
        } else {
            target
        };
        if let Some(i) = self.rows.iter().position(|r| r.hunk == header && r.line.is_none()) {
            self.cursor = i;
        }
    }

    pub fn select_commit(&mut self, i: usize) {
        self.log_sel = i.min(self.log.len().saturating_sub(1));
        self.show_commit();
    }

    pub fn select_pr(&mut self, i: usize) {
        let n = self.prs.as_ref().map_or(0, Lists::len);
        self.pr_sel = i.min(n.saturating_sub(1));
        if let Some(n) = self.selected_pr()
            && self.detail.as_ref().is_none_or(|d| d.number != n)
        {
            self.detail = None;
            self.ask(Ask::PrDetail(n));
        }
    }

    /// Checks out the selected pull request's branch, unless it is the one checked out.
    pub fn checkout_pr(&mut self) {
        let Some(d) = self.detail.as_deref() else { return };
        if self.status.branch.as_deref() == Some(d.head.as_str()) {
            self.say("This branch is already checked out", false);
            return;
        }
        let n = d.number;
        self.act_pr(Act::Checkout(n));
    }

    pub fn open_pr(&mut self) {
        if let Some(url) = self.detail.as_ref().map(|d| d.url.clone()).filter(|u| !u.is_empty()) {
            self.act_pr(Act::Open(url));
        }
    }

    /// Asks before merging the selected pull request, or says why it cannot be merged yet.
    pub fn merge_pr(&mut self) {
        let Some(d) = self.detail.as_deref() else { return };
        if let Some(why) = d.merge_blocked() {
            self.say(why, false);
            return;
        }
        self.confirm = Some(Confirm {
            question: format!("Merge #{} into {}?", d.number, d.base),
            what: Confirmed::Pr(Act::Merge(d.number)),
        });
    }

    /// A key while the view has focus; true when it took it.
    pub fn on_key(&mut self, ev: &KeyEvent) -> bool {
        if ev.mods.cmd {
            return false;
        }
        self.follow.set(true);
        self.files_follow.set(true);
        if self.commit.is_some() {
            return self.commit_key(ev).is_some();
        }
        if let Some(confirm) = self.confirm.take() {
            if matches!(&ev.key, Key::Enter) || matches!(&ev.key, Key::Text(t) if t == "y") {
                self.confirmed(confirm.what);
            }
            return true;
        }
        if self.help {
            self.help = false;
            return true;
        }
        let ch = match &ev.key {
            Key::Text(t) => t.as_str(),
            _ => "",
        };
        if let Some(took) = states::on_key(self, &ev.key, ch) {
            return took;
        }
        match ch {
            "1" => return self.switch(Mode::Changes),
            "2" => return self.switch(Mode::History),
            "3" => return self.switch(Mode::Prs),
            "?" => {
                self.help = true;
                return true;
            }
            _ => {}
        }
        match self.mode {
            Mode::Changes if self.status.files.is_empty() && self.loaded => self.clean_key(ch),
            Mode::Changes if self.layout == Layout::Stream => self.stream_key(ev, ch),
            Mode::Changes => self.list_key(ev, ch),
            Mode::History => self.history_key(&ev.key, ch),
            Mode::Prs => self.prs_key(&ev.key, ch),
        }
    }

    fn switch(&mut self, mode: Mode) -> bool {
        self.set_mode(mode);
        true
    }

    /// Keys of the clean tree: pull, push and refresh.
    fn clean_key(&mut self, ch: &str) -> bool {
        match ch {
            "p" => self.pull(),
            "P" => self.push(),
            "r" => self.ask(Ask::Refresh),
            "L" => self.toggle_layout(),
            "c" => self.open_commit(),
            "A" => {
                self.open_commit();
                self.toggle_amend();
            }
            _ => return false,
        }
        true
    }

    fn history_key(&mut self, key: &Key, ch: &str) -> bool {
        match (key, ch) {
            (Key::Down, _) | (_, "j") => self.select_commit(self.log_sel + 1),
            (Key::Up, _) | (_, "k") => self.select_commit(self.log_sel.saturating_sub(1)),
            (_, "g") => self.select_commit(0),
            (_, "G") => self.select_commit(usize::MAX),
            (_, "r") => self.ask(Ask::Refresh),
            _ => return false,
        }
        true
    }

    fn prs_key(&mut self, key: &Key, ch: &str) -> bool {
        match (key, ch) {
            (Key::Down, _) | (_, "j") => self.select_pr(self.pr_sel + 1),
            (Key::Up, _) | (_, "k") => self.select_pr(self.pr_sel.saturating_sub(1)),
            (Key::Enter, _) => {
                if let Some(n) = self.selected_pr() {
                    self.run_in_pane(format!("gh pr diff {n}"));
                }
            }
            (_, "c") => self.checkout_pr(),
            (_, "o") => self.open_pr(),
            (_, "m") => self.merge_pr(),
            (_, "r") => {
                self.ask(Ask::Prs);
                if let Some(n) = self.selected_pr() {
                    self.ask(Ask::PrDetail(n));
                }
            }
            _ => return false,
        }
        true
    }

    fn list_key(&mut self, ev: &KeyEvent, ch: &str) -> bool {
        let page = (self.diff_fit.get() / 2).max(1) as isize;
        let files_page = (self.files_fit.get() / 2).max(1) as isize;
        let diff = self.focus == Focus::Diff;
        match (&ev.key, ch) {
            (Key::Tab, _) => {
                self.focus = if diff { Focus::Files } else { Focus::Diff };
                self.anchor = None;
            }
            (Key::Escape, _) if self.anchor.is_some() => self.anchor = None,
            (Key::Escape, _) | (_, "h") if diff => self.focus = Focus::Files,
            (Key::Enter, _) | (_, "l") if !diff => self.focus = Focus::Diff,
            (Key::Down, _) | (_, "j") if diff => self.move_cursor(1),
            (Key::Up, _) | (_, "k") if diff => self.move_cursor(-1),
            (Key::Down, _) | (_, "j") => self.move_file(1),
            (Key::Up, _) | (_, "k") => self.move_file(-1),
            (_, "d" | "\u{4}") if ev.mods.ctrl => {
                if diff {
                    self.move_cursor(page);
                } else {
                    self.move_file(files_page);
                }
            }
            (_, "u" | "\u{15}") if ev.mods.ctrl => {
                if diff {
                    self.move_cursor(-page);
                } else {
                    self.move_file(-files_page);
                }
            }
            (Key::PageDown, _) => self.move_cursor(page * 2),
            (Key::PageUp, _) => self.move_cursor(-page * 2),
            (_, "g") if diff => self.cursor = 0,
            (_, "G") if diff => self.cursor = self.rows.len().saturating_sub(1),
            (_, "g") => self.move_file(-(self.sel as isize)),
            (_, "G") => self.move_file(self.status.files.len() as isize),
            (_, "]" | "n") => {
                self.focus = Focus::Diff;
                self.jump_hunk(true);
            }
            (_, "[" | "N") => {
                self.focus = Focus::Diff;
                self.jump_hunk(false);
            }
            (_, "v") if diff => {
                self.anchor = match self.anchor {
                    Some(_) => None,
                    None => Some(self.cursor),
                }
            }
            (_, " ") if diff => self.toggle_lines(false),
            (Key::Enter, _) if diff => self.toggle_lines(true),
            (_, " ") => self.toggle_file(),
            _ => return self.common_key(ch),
        }
        true
    }

    /// Keys both layouts of Changes share.
    fn common_key(&mut self, ch: &str) -> bool {
        match ch {
            "a" => self.toggle_all(),
            "d" | "x" => self.discard(),
            "c" => self.open_commit(),
            "A" => {
                self.open_commit();
                self.toggle_amend();
            }
            "P" => self.push(),
            "p" => self.pull(),
            "r" => self.ask(Ask::Refresh),
            "s" => self.split = !self.split,
            "L" => self.toggle_layout(),
            _ => return false,
        }
        true
    }

    /// A key in the commit box: Return commits, ⇧Return or ⌥Return starts a new line, Tab
    /// toggles amend, Escape leaves it (keeping the text), and the rest edit the text as a
    /// macOS field does (arrows with ⌥ by word and ⌘ to the line's ends, ⇧ to select, ⌥⌫ and
    /// ⌘⌫, ⌘A, ⌘Z, ⌘C and ⌘X). `None` when the box is closed or the key is another ⌘
    /// shortcut; else what to copy, if anything.
    pub fn commit_key(&mut self, ev: &KeyEvent) -> Option<Option<String>> {
        let commit = self.commit.as_mut()?;
        if ev.mods.cmd && matches!(ev.key, Key::Enter) {
            self.send_commit();
            return Some(None);
        }
        if ev.mods.cmd && !editing_shortcut(ev) {
            return None;
        }
        match &ev.key {
            Key::Escape => self.close_commit(),
            Key::Enter if ev.mods.shift || ev.mods.alt => commit.edit.insert("\n"),
            Key::Enter => self.send_commit(),
            Key::Tab => self.toggle_amend(),
            _ => return Some(commit.edit.key(ev, None).copy),
        }
        Some(None)
    }
}

impl Default for View {
    fn default() -> Self {
        View::new()
    }
}

/// The ⌘ keys a text field keeps for itself rather than passing on as app shortcuts.
fn editing_shortcut(ev: &KeyEvent) -> bool {
    match &ev.key {
        Key::Left | Key::Right | Key::Up | Key::Down | Key::Backspace | Key::Delete => true,
        Key::Command(c) => matches!(c.to_ascii_lowercase(), 'a' | 'c' | 'x' | 'z'),
        _ => false,
    }
}

/// Runs what the view in the focused pane asked the app for: a command in a new pane below
/// it, and text on the clipboard.
pub fn serve(s: &mut crate::State, tx: &mut rune::Tx) {
    let tab = &mut s.tabs[s.active];
    let Some(git) = tab.focused_mut().git.as_deref_mut() else {
        return;
    };
    let (run, copy) = (git.run.take(), git.copy.take());
    if let Some(text) = copy {
        tx.copy(text);
    }
    if let Some(command) = run {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        let script = format!("{command}; exec \"${{SHELL:-/bin/zsh}}\" -l");
        let wake = s.wake.clone();
        s.tabs[s.active].split_running(
            vec![shell, "-lc".into(), script],
            crate::panes::Split::Down,
            wake.as_ref(),
        );
    }
}

/// The unified rows of `diff`: each hunk's header, then its lines but the "no newline" marks.
pub fn rows(diff: &Diff) -> Vec<Row> {
    let mut out = Vec::new();
    for (h, hunk) in diff.hunks.iter().enumerate() {
        out.push(Row { hunk: h, line: None });
        for (i, line) in hunk.lines.iter().enumerate() {
            if line.kind != Kind::NoNewline {
                out.push(Row { hunk: h, line: Some(i) });
            }
        }
    }
    out
}

/// The side-by-side rows of `diff`: context on both sides, and each run of removed lines beside
/// the added lines after it.
pub fn pairs(diff: &Diff) -> Vec<Pair> {
    let mut out = Vec::new();
    for (h, hunk) in diff.hunks.iter().enumerate() {
        out.push(Pair {
            hunk: h,
            left: None,
            right: None,
            header: true,
        });
        let lines = &hunk.lines;
        let mut i = 0;
        while i < lines.len() {
            match lines[i].kind {
                Kind::Context => {
                    out.push(Pair {
                        hunk: h,
                        left: Some(i),
                        right: Some(i),
                        header: false,
                    });
                    i += 1;
                }
                Kind::NoNewline => i += 1,
                Kind::Removed | Kind::Added => {
                    let take = |from: usize, kind| {
                        (from..lines.len())
                            .filter(|&k| lines[k].kind != Kind::NoNewline)
                            .take_while(|&k| lines[k].kind == kind)
                            .collect::<Vec<_>>()
                    };
                    let dels = take(i, Kind::Removed);
                    let after = dels.last().map_or(i, |&k| k + 1);
                    let adds = take(after, Kind::Added);
                    let end = adds.last().or(dels.last()).map_or(i + 1, |&k| k + 1);
                    for k in 0..dels.len().max(adds.len()) {
                        out.push(Pair {
                            hunk: h,
                            left: dels.get(k).copied(),
                            right: adds.get(k).copied(),
                            header: false,
                        });
                    }
                    i = end;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

    fn key(k: Key) -> KeyEvent {
        KeyEvent {
            key: k,
            mods: Mods::default(),
        }
    }

    fn text(t: &str) -> KeyEvent {
        key(Key::Text(t.into()))
    }

    #[test]
    fn the_wheel_scrolls_the_file_list_until_a_key() {
        let mut v = sample();
        v.files_fit.set(3);
        v.scroll_files(2, 8);
        assert_eq!((v.files_top.get(), v.files_follow.get()), (2, false));
        v.scroll_files(10, 8);
        assert_eq!(v.files_top.get(), 5, "stops at the last rows");
        v.scroll_files(-10, 8);
        assert_eq!(v.files_top.get(), 0);
        v.on_key(&key(Key::Down));
        assert!(v.files_follow.get(), "a key brings the selection back in sight");
    }

    #[test]
    fn rows_and_pairs_line_up_changes() {
        let v = sample();
        let (_, diff) = v.diff.as_ref().unwrap();
        assert_eq!(
            v.rows.len(),
            2 + diff.hunks.iter().map(|h| h.lines.len()).sum::<usize>()
        );
        let first = &v.pairs[1..];
        assert!(
            first[0].left == Some(0) && first[0].right == Some(0),
            "context on both sides"
        );
        let paired: Vec<_> = v
            .pairs
            .iter()
            .filter(|p| p.left.is_some() && p.right.is_some())
            .collect();
        assert!(
            paired.iter().any(|p| p.left != p.right),
            "a removed line beside its added one"
        );
        let lone: Vec<_> = v.pairs.iter().filter(|p| p.left.is_none() && !p.header).collect();
        assert_eq!(lone.len(), 1 + 3, "the extra added lines stand alone");
        for (i, r) in v.rows.iter().enumerate() {
            assert_eq!(v.row_of(r.hunk, r.line), Some(i));
        }
    }

    #[test]
    fn keys_move_switch_focus_and_open_the_commit_box() {
        let mut v = sample();
        assert_eq!(v.focus, Focus::Diff);
        let at = v.cursor;
        assert!(v.rows[at].line.is_some(), "starts on the first change");
        v.on_key(&text("j"));
        assert_eq!(v.cursor, at + 1);
        v.on_key(&key(Key::Tab));
        assert_eq!(v.focus, Focus::Files);
        let sel = v.sel;
        v.on_key(&text("j"));
        assert_eq!(v.sel, sel + 1);
        assert_eq!(
            v.diff.as_ref().map(|(f, _)| f.path.as_str()),
            v.file().map(|f| f.path.as_str()),
            "the diff follows the selection"
        );
        v.on_key(&text("c"));
        for t in ["f", "i", "x"] {
            v.on_key(&text(t));
        }
        assert_eq!(v.commit.as_ref().unwrap().message(), "fix");
        v.on_key(&key(Key::Tab));
        assert!(v.commit.as_ref().unwrap().amend);
        v.on_key(&key(Key::Escape));
        assert!(v.commit.is_none());
        v.on_key(&text("?"));
        assert!(v.help);
        v.on_key(&text("x"));
        assert!(!v.help);
    }

    fn with(k: Key, f: impl FnOnce(&mut Mods)) -> KeyEvent {
        let mut mods = Mods::default();
        f(&mut mods);
        KeyEvent { key: k, mods }
    }

    #[test]
    fn the_commit_box_edits_like_a_field() {
        let mut v = sample();
        v.on_key(&text("c"));
        v.type_text("fix: the parser");
        let message = |v: &View| v.commit.as_ref().unwrap().message().to_string();
        let send = |v: &mut View, ev: KeyEvent| v.commit_key(&ev).expect("the box takes it");
        // ⌥← by word, then type in the middle.
        send(&mut v, with(Key::Left, |m| m.alt = true));
        send(&mut v, text("new "));
        assert_eq!(message(&v), "fix: the new parser");
        // ⌥⌫ deletes the word before the caret.
        send(&mut v, with(Key::Backspace, |m| m.alt = true));
        assert_eq!(message(&v), "fix: the parser");
        // ⌘← to the start, ⇧⌥→ selects a word, typing replaces it.
        send(&mut v, with(Key::Left, |m| m.cmd = true));
        send(
            &mut v,
            with(Key::Right, |m| {
                m.alt = true;
                m.shift = true;
            }),
        );
        send(&mut v, text("feat"));
        assert_eq!(message(&v), "feat: the parser");
        // ⌘A then ⌘C copies all; Delete forward removes a character.
        send(&mut v, with(Key::Command('a'), |m| m.cmd = true));
        let copied = send(&mut v, with(Key::Command('c'), |m| m.cmd = true));
        assert_eq!(copied.as_deref(), Some("feat: the parser"));
        send(&mut v, key(Key::Home));
        send(&mut v, key(Key::Delete));
        assert_eq!(message(&v), "eat: the parser");
        // Pasted text replaces the selection.
        send(&mut v, with(Key::Command('a'), |m| m.cmd = true));
        v.type_text("docs: x");
        assert_eq!(message(&v), "docs: x");
        // ⇧Return starts a body; other ⌘ shortcuts pass on.
        send(&mut v, with(Key::Enter, |m| m.shift = true));
        assert_eq!(message(&v), "docs: x\n");
        assert_eq!(v.commit_key(&with(Key::Command('t'), |m| m.cmd = true)), None);
    }

    #[test]
    fn amending_with_no_message_starts_from_the_last_one() {
        let mut v = sample();
        v.on_key(&text("A"));
        let c = v.commit.as_ref().unwrap();
        assert!(c.amend);
        assert_eq!(c.message(), v.last);
    }

    #[test]
    fn discarding_asks_first_and_never_touches_staged_files() {
        let mut v = sample();
        v.focus = Focus::Files;
        v.on_key(&text("d"));
        let c = v.confirm.clone().unwrap();
        assert!(c.question.starts_with("Discard all changes to app/src/main.rs"));
        v.on_key(&text("n"));
        assert!(v.confirm.is_none() && v.toast.is_none(), "anything but y cancels");
        v.sel = 0;
        assert_eq!(v.file().unwrap().section, Section::Staged);
        v.on_key(&text("d"));
        assert!(v.confirm.is_none());
        assert!(!v.toast.as_ref().unwrap().ok);
    }

    #[test]
    fn a_line_range_stages_only_its_lines() {
        let mut v = sample();
        let start = v.cursor;
        v.on_key(&text("v"));
        v.on_key(&text("j"));
        let (hunk, lines) = v.picked().unwrap();
        assert_eq!((hunk, lines.unwrap().len()), (0, 2));
        assert_eq!(v.anchor, Some(start));
        v.on_key(&text(" "));
        assert_eq!(v.anchor, None);
        assert_eq!(v.toast.as_ref().unwrap().text, "Staged the selection");
    }

    #[test]
    fn a_refresh_keeps_the_selected_file() {
        let mut v = sample();
        let path = v.file().unwrap().path.clone();
        let mut status = v.status.clone();
        status.files.remove(0);
        v.set_status(status, String::new(), None);
        assert_eq!(v.file().unwrap().path, path);
    }
}
