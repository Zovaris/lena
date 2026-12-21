//! The stream layout of Changes: every changed file in one scroll, each a 32-point header
//! (a checkbox that stages it, a fold arrow, its letter, path and counts, and where it stands)
//! over its hunks. Changed files start open, staged and untracked ones folded. The keys walk
//! its rows; Space stages the file, the hunk or the picked lines under the cursor. Only the
//! rows in sight are built. The same file headers and hunks draw a commit's files, read only,
//! in History and beside a clean tree.

mod draw;
mod rows;

pub use draw::{commit_files, view};
pub use rows::{commit_row, commit_rows};

use rune::{Key, KeyEvent};

use super::git::{Diff, File, Kind, Section};
use super::wrap::Top;
use super::{FileKey, Focus, View, key_of};

/// A file header's height.
pub const HEAD: f32 = 32.0;

/// One row of the stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SRow {
    /// A file's header, by its index in the status.
    File(usize),
    Hunk(usize, usize),
    Line(usize, usize, usize),
    /// Under an open file: loading, binary, or no textual change.
    Note(usize),
}

impl SRow {
    pub fn file(self) -> usize {
        match self {
            SRow::File(i) | SRow::Hunk(i, _) | SRow::Line(i, ..) | SRow::Note(i) => i,
        }
    }
}

/// The order of the stream: changed files, then staged, then untracked.
fn rank(s: Section) -> u8 {
    match s {
        Section::Unstaged => 0,
        Section::Staged => 1,
        Section::Untracked => 2,
    }
}

impl View {
    /// Whether `f` is open in the stream: changed files start open, the others folded.
    pub fn open(&self, f: &File) -> bool {
        (f.section == Section::Unstaged) != self.toggled.contains(&key_of(f))
    }

    /// Builds the stream's rows again, keeping the cursor on the same line, hunk or file.
    pub fn rebuild_stream(&mut self) {
        let at = self.stream.get(self.s_cursor).copied().map(|r| self.identify(r));
        let mut order: Vec<usize> = (0..self.status.files.len()).collect();
        order.sort_by_key(|&i| rank(self.status.files[i].section));
        let mut out = Vec::new();
        for i in order {
            let f = &self.status.files[i];
            out.push(SRow::File(i));
            if !self.open(f) {
                continue;
            }
            match self.diffs.get(&key_of(f)) {
                Some(d) if !d.binary && !d.hunks.is_empty() => {
                    for (h, hunk) in d.hunks.iter().enumerate() {
                        out.push(SRow::Hunk(i, h));
                        for (l, line) in hunk.lines.iter().enumerate() {
                            if line.kind != Kind::NoNewline {
                                out.push(SRow::Line(i, h, l));
                            }
                        }
                    }
                }
                _ => out.push(SRow::Note(i)),
            }
        }
        self.stream = out;
        let found = at.and_then(|(key, h, l)| {
            let same = |r: &SRow| self.identify(*r) == (key.clone(), h, l);
            self.stream
                .iter()
                .position(same)
                .or_else(|| self.stream.iter().position(|r| self.identify(*r).0 == key))
        });
        self.s_cursor = found.unwrap_or(self.s_cursor).min(self.stream.len().saturating_sub(1));
        if found.is_none() {
            self.s_anchor = None;
        }
    }

    fn identify(&self, r: SRow) -> (Option<FileKey>, Option<usize>, Option<usize>) {
        let key = self.status.files.get(r.file()).map(key_of);
        match r {
            SRow::Hunk(_, h) => (key, Some(h), None),
            SRow::Line(_, h, l) => (key, Some(h), Some(l)),
            _ => (key, None, None),
        }
    }

    fn stream_diff(&self, i: usize) -> Option<(File, Diff)> {
        let f = self.status.files.get(i)?;
        Some((f.clone(), self.diffs.get(&key_of(f))?.clone()))
    }

    /// The file, hunk and lines the next stage acts on in the stream: the range from the
    /// anchor or the cursor's line, or the whole hunk on its header.
    pub fn stream_picked(&self) -> Option<(usize, usize, Option<Vec<usize>>)> {
        match *self.stream.get(self.s_cursor)? {
            SRow::Hunk(i, h) => Some((i, h, None)),
            SRow::Line(i, h, l) => {
                let (a, b) = match self.s_anchor {
                    Some(x) => (x.min(self.s_cursor), x.max(self.s_cursor)),
                    None => (self.s_cursor, self.s_cursor),
                };
                let lines: Vec<usize> = self.stream[a..=b]
                    .iter()
                    .filter_map(|r| match *r {
                        SRow::Line(fi, hi, li) if fi == i && hi == h => Some(li),
                        _ => None,
                    })
                    .collect();
                Some((i, h, Some(if lines.is_empty() { vec![l] } else { lines })))
            }
            _ => None,
        }
    }

    /// Folds or opens file `i`, the cursor going to its header.
    pub fn fold(&mut self, i: usize) {
        let Some(f) = self.status.files.get(i) else { return };
        let key = key_of(f);
        if !self.toggled.remove(&key) {
            self.toggled.insert(key);
        }
        self.s_anchor = None;
        self.rebuild_stream();
        if let Some(at) = self.stream.iter().position(|r| *r == SRow::File(i)) {
            self.s_cursor = at;
        }
        self.ask_diffs();
    }

    /// Stages or unstages what the cursor is on in the stream.
    fn stream_space(&mut self) {
        let Some(&r) = self.stream.get(self.s_cursor) else {
            return;
        };
        if let SRow::File(i) | SRow::Note(i) = r {
            if let Some(f) = self.status.files.get(i).cloned() {
                self.toggle(&f);
            }
            return;
        }
        let Some((i, h, lines)) = self.stream_picked() else {
            return;
        };
        let Some((file, diff)) = self.stream_diff(i) else {
            return;
        };
        self.s_anchor = None;
        self.stage_pick(&file, &diff, h, lines);
    }

    pub(super) fn discard_stream(&mut self) {
        let Some(&r) = self.stream.get(self.s_cursor) else {
            return;
        };
        let Some((file, diff)) = self
            .stream_diff(r.file())
            .or_else(|| self.status.files.get(r.file()).map(|f| (f.clone(), Diff::default())))
        else {
            return;
        };
        let lines = match r {
            SRow::Hunk(..) | SRow::Line(..) => self.stream_picked().map(|(_, h, l)| (h, l)),
            _ => None,
        };
        self.ask_discard(&file, Some(&diff), lines);
    }

    /// Moves the stream's cursor by `by` rows; in a line taller than the view, first scrolls
    /// through the rest of it.
    fn move_stream(&mut self, by: isize) {
        let n = self.stream.len();
        if n > 0 && !self.scroll_through_stream(by) {
            self.s_cursor = (self.s_cursor as isize + by).clamp(0, n as isize - 1) as usize;
        }
    }

    /// Moves the stream's cursor by about `lines` lines as drawn.
    fn page_stream(&mut self, lines: isize) {
        if self.scroll_through_stream(lines) {
            return;
        }
        let to = self.stream_rows().step(Top::row(self.s_cursor), lines).row;
        if to == self.s_cursor {
            self.move_stream(lines.signum());
        } else {
            self.s_cursor = to;
        }
    }

    fn scroll_through_stream(&self, by: isize) -> bool {
        let to = self
            .stream_rows()
            .through(self.s_top.get(), self.s_cursor, self.sight.get().h, by);
        to.map(|to| self.s_top.set(to)).is_some()
    }

    /// Moves to the next or previous file or hunk header.
    fn jump_stream(&mut self, forward: bool) {
        let head = |r: &SRow| matches!(r, SRow::File(_) | SRow::Hunk(..));
        let at = self.s_cursor;
        let found = if forward {
            self.stream.iter().skip(at + 1).position(head).map(|k| at + 1 + k)
        } else {
            self.stream[..at].iter().rposition(head)
        };
        if let Some(k) = found {
            self.s_cursor = k;
        }
    }

    pub(super) fn stream_key(&mut self, ev: &KeyEvent, ch: &str) -> bool {
        let page = self.sight.get().half_page();
        self.focus = Focus::Diff;
        match (&ev.key, ch) {
            (Key::Escape, _) if self.s_anchor.is_some() => self.s_anchor = None,
            (Key::Down, _) | (_, "j") => self.move_stream(1),
            (Key::Up, _) | (_, "k") => self.move_stream(-1),
            (_, "d" | "\u{4}") if ev.mods.ctrl => self.page_stream(page),
            (_, "u" | "\u{15}") if ev.mods.ctrl => self.page_stream(-page),
            (Key::PageDown, _) => self.page_stream(page * 2),
            (Key::PageUp, _) => self.page_stream(-page * 2),
            (_, "g") => self.s_cursor = 0,
            (_, "G") => self.s_cursor = self.stream.len().saturating_sub(1),
            (_, "]" | "n") | (Key::Tab, _) => self.jump_stream(true),
            (_, "[" | "N") => self.jump_stream(false),
            (_, "v") => {
                self.s_anchor = match self.s_anchor {
                    Some(_) => None,
                    None => Some(self.s_cursor),
                }
            }
            (_, " ") => self.stream_space(),
            (Key::Enter, _) | (_, "z") => {
                if let Some(r) = self.stream.get(self.s_cursor) {
                    self.fold(r.file());
                }
            }
            _ => return self.common_key(ch),
        }
        true
    }

    /// Puts the stream's cursor on row `k` from a click.
    pub fn click_stream(&mut self, k: usize) {
        self.s_cursor = k.min(self.stream.len().saturating_sub(1));
        self.s_anchor = None;
        self.follow.set(false);
    }
}

#[cfg(test)]
mod tests;
