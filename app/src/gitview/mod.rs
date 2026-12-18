//! The git view: a native panel, opened as a pane like the tool panels, that lists the work
//! tree's changes (staged, unstaged and untracked), shows the selected file's diff, stages and
//! unstages files, hunks and single lines, discards with a confirmation, commits (or amends),
//! and pushes and pulls in the background. Keyboard first: `?` lists the keys. All git work
//! happens on the [`worker`] thread; the view only sends it requests and draws what comes back.

pub mod git;
mod view;
pub mod worker;

use std::cell::Cell;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use rune::{Key, KeyEvent, TextEdit, Waker};

pub use view::view;

use git::{Diff, File, Kind, Op, Section, Status, Way};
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
/// and deletes, undo and paste behave as in any macOS field.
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

/// A change waiting for "y" before it throws work away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirm {
    pub question: String,
    pub op: Op,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub text: String,
    pub ok: bool,
    pub at: Instant,
}

/// The state of one git view.
pub struct View {
    link: Option<Link>,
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
    pub rows: Vec<Row>,
    pub pairs: Vec<Pair>,
    /// Each hunk's rows: its header's, then each line's (`usize::MAX` for a "no newline" mark),
    /// so a side-by-side row finds its unified row at once.
    index: Vec<Vec<usize>>,
    /// The diff row under the cursor, and where a line range started (`v`).
    pub cursor: usize,
    pub anchor: Option<usize>,
    /// Side by side, when the pane is wide enough.
    pub split: bool,
    pub commit: Option<Commit>,
    pub confirm: Option<Confirm>,
    pub toast: Option<Toast>,
    pub help: bool,
    /// "Pushing" or "Pulling" while one runs.
    pub busy: Option<&'static str>,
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
}

impl View {
    /// A view of the repository at `root` with no worker, for scenes and tests.
    pub fn new() -> Self {
        View {
            link: None,
            loaded: false,
            status: Status::default(),
            last: String::new(),
            worktree: None,
            pr: None,
            sel: 0,
            focus: Focus::Files,
            diff: None,
            rows: Vec::new(),
            pairs: Vec::new(),
            index: Vec::new(),
            cursor: 0,
            anchor: None,
            split: false,
            commit: None,
            confirm: None,
            toast: None,
            help: false,
            busy: None,
            files_top: Cell::new(0),
            diff_top: Cell::new(0),
            files_fit: Cell::new(20),
            diff_fit: Cell::new(30),
            follow: Cell::new(true),
            files_follow: Cell::new(true),
            wheel: 0.0,
        }
    }

    /// A view with its worker running.
    pub fn start(root: PathBuf, wake: Waker) -> Self {
        View {
            link: Some(worker::start(root, wake)),
            ..View::new()
        }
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
                if self.file() == Some(&file) {
                    self.set_diff(file, diff);
                }
            }
            News::Pr(pr) => self.pr = pr,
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
        let before = self.file().map(|f| (f.section, f.path.clone()));
        self.status = status;
        self.last = last;
        self.worktree = worktree;
        self.loaded = true;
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
        if self.file().map(|f| (f.section, f.path.clone())) != before {
            self.select(self.sel);
        }
    }

    /// Takes the diff of the file shown, keeping the cursor where it was as far as it can.
    pub fn set_diff(&mut self, file: File, diff: Diff) {
        let same = self.diff.as_ref().is_some_and(|(f, _)| *f == file);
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

    /// Selects file `i` and asks for its diff.
    fn select(&mut self, i: usize) {
        self.sel = i.min(self.status.files.len().saturating_sub(1));
        let file = self.file().cloned();
        if self.diff.as_ref().map(|(f, _)| f) != file.as_ref() {
            self.diff = None;
            self.rows.clear();
            self.pairs.clear();
            self.cursor = 0;
            self.anchor = None;
        }
        self.follow.set(true);
        self.files_follow.set(true);
        self.ask(Ask::Diff(file));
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

    /// Space on a file: stages it, or unstages it when staged.
    pub fn toggle_file(&mut self) {
        let Some(file) = self.file().cloned() else { return };
        let op = match file.section {
            Section::Staged => Op::Unstage(Self::paths(&file)),
            _ => Op::Stage(Self::paths(&file)),
        };
        self.act(op);
    }

    /// `a`: stages everything, or unstages everything when nothing is left to stage.
    pub fn toggle_all(&mut self) {
        let unstaged = self.status.files.iter().any(|f| f.section != Section::Staged);
        let all = vec![".".to_string()];
        self.act(if unstaged { Op::Stage(all) } else { Op::Unstage(all) });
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

    /// Space in the diff: stages (or unstages, in the staged list) the picked lines; `whole`
    /// takes the cursor's whole hunk.
    pub fn toggle_lines(&mut self, whole: bool) {
        let (Some((file, diff)), Some((hunk, lines))) = (&self.diff, self.picked()) else {
            return;
        };
        let lines = if whole { None } else { lines };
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
        self.anchor = None;
        self.act(op);
    }

    /// `d`: asks before throwing away the selected file's changes, or, in the diff, the
    /// picked lines.
    pub fn discard(&mut self) {
        let Some(file) = self.file().cloned() else { return };
        if file.section == Section::Staged {
            self.say("Unstage it first to discard it", false);
            return;
        }
        let untracked = file.section == Section::Untracked;
        let lines = (self.focus == Focus::Diff && !untracked)
            .then(|| self.picked())
            .flatten();
        let confirm = match (lines, &self.diff) {
            (Some((hunk, lines)), Some((_, diff))) => {
                let Some(patch) = git::patch(diff, hunk, lines.as_deref(), Way::Reverse) else {
                    return;
                };
                Confirm {
                    question: format!(
                        "Discard the {} in {}?",
                        if lines.is_some() { "selected lines" } else { "hunk" },
                        file.path
                    ),
                    op: Op::Apply {
                        patch,
                        cached: false,
                        way: Way::Reverse,
                    },
                }
            }
            _ => Confirm {
                question: if untracked {
                    format!("Delete {}?", file.path)
                } else {
                    format!("Discard all changes to {}?", file.path)
                },
                op: Op::Discard {
                    path: file.path.clone(),
                    untracked,
                },
            },
        };
        self.confirm = Some(confirm);
    }

    /// Opens the commit box.
    pub fn open_commit(&mut self) {
        self.commit.get_or_insert_with(Commit::default);
    }

    /// Commits with the message written; amending with an empty one keeps the last message.
    pub fn send_commit(&mut self) {
        let Some(commit) = self.commit.take() else { return };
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

    fn push(&mut self) {
        if self.busy.is_none() {
            self.act(Op::Push);
        }
    }

    fn pull(&mut self) {
        if self.busy.is_none() {
            self.act(Op::Pull);
        }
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
                self.act(confirm.op);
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
            (_, "a") => self.toggle_all(),
            (_, "d") => self.discard(),
            (_, "c") => self.open_commit(),
            (_, "A") => {
                self.open_commit();
                self.toggle_amend();
            }
            (_, "P") => self.push(),
            (_, "p") => self.pull(),
            (_, "r") => self.ask(Ask::Refresh),
            (_, "s") => self.split = !self.split,
            (_, "?") => self.help = true,
            _ => return false,
        }
        true
    }

    /// A key in the commit box: Return commits, ⇧Return or ⌥Return starts a new line, Tab
    /// toggles amend, Escape closes it, and the rest edit the text as a macOS field does
    /// (arrows with ⌥ by word and ⌘ to the line's ends, ⇧ to select, ⌥⌫ and ⌘⌫, ⌘A, ⌘Z, ⌘C
    /// and ⌘X). `None` when the box is closed or the key is another ⌘ shortcut; else what to
    /// copy, if anything.
    pub fn commit_key(&mut self, ev: &KeyEvent) -> Option<Option<String>> {
        let commit = self.commit.as_mut()?;
        if ev.mods.cmd && !editing_shortcut(ev) {
            return None;
        }
        match &ev.key {
            Key::Escape => self.commit = None,
            Key::Enter if ev.mods.shift || ev.mods.alt => commit.edit.insert("\n"),
            Key::Enter => self.send_commit(),
            Key::Tab => self.toggle_amend(),
            _ => return Some(commit.edit.key(ev, None).copy),
        }
        Some(None)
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

/// A fixed view for the `git-view` scene: a branch ahead of its upstream with a pull request,
/// files in every list, and a diff with a changed word, the cursor on its added line.
pub fn sample() -> View {
    let status = git::parse_status(
        "# branch.oid 4be1d59aa1\0# branch.head feat/git-view\0# branch.upstream origin/feat/git-view\0\
         # branch.ab +2 -0\0\
         1 M. N... 100644 100644 100644 a b app/src/panes.rs\0\
         1 A. N... 000000 100644 100644 a b app/src/gitview/mod.rs\0\
         1 .M N... 100644 100644 100644 a b app/src/main.rs\0\
         1 .M N... 100644 100644 100644 a b DESIGN.md\0\
         1 .D N... 100644 100644 000000 a b scripts/old.sh\0\
         ? snapshots/git-view.png\0",
    );
    let diff = git::parse_diff(SAMPLE_DIFF);
    let mut v = View::new();
    v.set_status(
        status,
        "feat(app): open tool panels at the repository root".into(),
        None,
    );
    v.pr = Some(Pr {
        number: 131,
        state: crate::pr::State::Open,
        checks: crate::pr::Checks::Passing,
    });
    v.sel = v
        .status
        .files
        .iter()
        .position(|f| f.path == "app/src/main.rs")
        .unwrap_or(0);
    let file = v.status.files[v.sel].clone();
    v.set_diff(file, diff);
    v.focus = Focus::Diff;
    v
}

const SAMPLE_DIFF: &str = "diff --git a/app/src/main.rs b/app/src/main.rs
index 3e7262e..4be1d59 100644
--- a/app/src/main.rs
+++ b/app/src/main.rs
@@ -598,12 +598,14 @@ impl State {
     /// Opens `tool` in a pane split off the active tab's focused pane in `split`'s direction, or
     /// closes it when the tab already shows it.
     pub fn open_tool(&mut self, tool: Tool, split: Split) {
-        self.tabs[self.active].open_tool(tool, split, self.wake.as_ref());
+        let tab = &mut self.tabs[self.active];
+        tab.open_tool(tool, split, self.wake.as_ref());
         self.watch();
     }

     /// Runs `action`; the outcome says what is left for the window to do.
     pub fn run(&mut self, action: Action) -> Outcome {
-        let n = self.tabs.len();
+        let count = self.tabs.len();
         let tab = &mut self.tabs[self.active];
         match action {
@@ -1204,7 +1206,8 @@ fn grid_origin(sidebar: bool, rect: Rect) -> (f32, f32) {
 /// A pane at `rect` in the body: its grid inside the padding, dimmed with `dim` over it while
 /// another pane has focus. A press focuses it.
 fn pane_view(pane: &Pane, rect: Rect, dim: Option<Rgb>) -> El {
+    if let Some(git) = &pane.git {
+        return gitview::view(git, pane.id, rect, dim);
+    }
     let id = pane.id;
     let (w, h) = (f32::from(pane.cols) * cell_w(), pane.rows.len() as f32 * cell_h());
";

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
        assert!(v.diff.is_none(), "the old diff goes while the new one loads");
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
