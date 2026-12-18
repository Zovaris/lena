//! The stream layout of Changes: every changed file in one scroll, each a 32-point header
//! (a checkbox that stages it, a fold arrow, its letter, path and counts, and where it stands)
//! over its hunks. Changed files start open, staged and untracked ones folded. The keys walk
//! its rows; Space stages the file, the hunk or the picked lines under the cursor. Only the
//! rows in sight are built. The same file headers and hunks draw a commit's files, read only,
//! in History and beside a clean tree.

use std::collections::HashSet;

use rune::{El, Key, KeyEvent, Tx, WheelEvent, el, row};

use super::git::{Changed, Diff, File, Kind, Section};
use super::look::{
    CHAR_W, LINE, Offer, code, counts, diff_line, glyph, gutter, hunk_header, label, letter_ink, shown_letter,
};
use super::view::with;
use super::{FileKey, Focus, Layout, View, key_of};
use crate::State;
use crate::chrome::icons;
use crate::chrome::mono;
use crate::panes::PaneId;
use crate::theme::{color, p};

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

    fn height(self) -> f32 {
        match self {
            SRow::File(_) => HEAD,
            _ => LINE,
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

    fn move_stream(&mut self, by: isize) {
        let n = self.stream.len();
        if n > 0 {
            self.s_cursor = (self.s_cursor as isize + by).clamp(0, n as isize - 1) as usize;
        }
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
        let page = (self.s_fit.get() / 2).max(1) as isize;
        self.focus = Focus::Diff;
        match (&ev.key, ch) {
            (Key::Escape, _) if self.s_anchor.is_some() => self.s_anchor = None,
            (Key::Down, _) | (_, "j") => self.move_stream(1),
            (Key::Up, _) | (_, "k") => self.move_stream(-1),
            (_, "d" | "\u{4}") if ev.mods.ctrl => self.move_stream(page),
            (_, "u" | "\u{15}") if ev.mods.ctrl => self.move_stream(-page),
            (Key::PageDown, _) => self.move_stream(page * 2),
            (Key::PageUp, _) => self.move_stream(-page * 2),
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
    }
}

/// The first row drawn so that `cursor` is in sight in `h` points, from the last `top`.
fn top_for(rows: &[SRow], top: usize, cursor: usize, h: f32) -> usize {
    let mut top = top.min(rows.len().saturating_sub(1));
    if cursor < top {
        return cursor;
    }
    // Leave a little room below the cursor, as an editor does.
    let room = LINE * 2.0;
    let span = |a: usize, b: usize| rows[a..=b].iter().map(|r| r.height()).sum::<f32>();
    while top < cursor && span(top, cursor.min(rows.len() - 1)) > h - room {
        top += 1;
    }
    top
}

/// What a file header says at its end.
fn standing(v: &View, f: &File) -> String {
    let both = v.status.files.iter().filter(|g| g.path == f.path).count() > 1;
    match f.section {
        Section::Staged if f.letter == 'A' => "staged · new file".into(),
        Section::Staged if both => "staged · more changes below".into(),
        Section::Staged => "staged".into(),
        Section::Unstaged if both => "partly staged".into(),
        Section::Unstaged => "not staged".into(),
        Section::Untracked => "untracked".into(),
    }
}

/// A file header: checkbox, fold arrow, letter, path with its folder dimmed, counts, and what
/// it is at the end.
#[allow(clippy::too_many_arguments)]
pub fn file_head(
    key: String,
    letter: char,
    path: &str,
    lines: Option<(u32, u32)>,
    open: bool,
    check: Option<(bool, bool)>,
    note: Option<String>,
    w: f32,
    lit: bool,
) -> El {
    let pal = p();
    let (dir, name) = match path.rsplit_once('/') {
        Some((d, n)) => (format!("{d}/"), n.to_string()),
        None => (String::new(), path.to_string()),
    };
    let chevron = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    let mut r = row()
        .key(key)
        .w(w)
        .h(HEAD)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .fill(color(if lit { pal.raised } else { pal.bar }))
        .border_sides([1.0, 0.0, 1.0, 0.0], color(pal.line));
    if let Some((on, partly)) = check {
        let g = match (on, partly) {
            (_, true) => &super::glyphs::SQUARE_MINUS,
            (true, _) => &icons::SQUARE_CHECK,
            _ => &icons::SQUARE,
        };
        r = r.child(glyph(g, 14.0, if on || partly { pal.accent } else { pal.faint }));
    }
    r.child(glyph(chevron, 12.0, pal.faint))
        .child(code(shown_letter(letter).to_string(), letter_ink(letter)).w(CHAR_W * 1.5))
        .child(
            row()
                .shrink()
                .child(
                    rune::text(dir)
                        .font(mono(12.5, 400.0))
                        .color(color(pal.faint))
                        .truncate_head()
                        .shrink(),
                )
                .child(
                    rune::text(name)
                        .font(mono(12.5, 500.0))
                        .color(color(pal.fg))
                        .max_lines(1),
                ),
        )
        .children(lines.map(|(a, r)| counts(a, r)))
        .child(el().grow(1.0))
        .children(note.map(|n| label(n, 11.5, pal.faint)))
}

/// The stream of Changes in `w` × `h`.
pub fn view(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let rows = &v.stream;
    let col = rune::col().key("git-stream").w(w).h(h).clip_rounded(0.0).on_wheel(
        move |s: &mut State, ev: WheelEvent, _: &mut Tx| {
            let tab = &mut s.tabs[s.active];
            let Some(v) = tab.pane_mut(id).and_then(|p| p.git.as_deref_mut()) else {
                return false;
            };
            v.wheel += ev.dy;
            let n = (v.wheel / LINE).trunc();
            if n != 0.0 {
                v.wheel -= n * LINE;
                v.scroll_stream(-(n as isize));
            }
            true
        },
    );
    if rows.is_empty() {
        return col;
    }
    let top = if v.follow.get() {
        top_for(rows, v.s_top.get(), v.s_cursor, h)
    } else {
        v.s_top.get().min(rows.len() - 1)
    };
    v.s_top.set(top);
    let max_no = v
        .diffs
        .values()
        .flat_map(|d| {
            d.hunks
                .iter()
                .map(|h| (h.old_start + h.old_len).max(h.new_start + h.new_len))
        })
        .max()
        .unwrap_or(1);
    let gw = gutter(max_no);
    let range = v.s_anchor.map(|a| (a.min(v.s_cursor), a.max(v.s_cursor)));
    let lit = |k: usize| k == v.s_cursor || range.is_some_and(|(a, b)| (a..=b).contains(&k));
    let paths: HashSet<&str> = {
        let mut seen = HashSet::new();
        v.status
            .files
            .iter()
            .filter(|f| !seen.insert(f.path.as_str()))
            .map(|f| f.path.as_str())
            .collect()
    };
    let cursor_hunk = match v.stream.get(v.s_cursor) {
        Some(SRow::Hunk(i, h) | SRow::Line(i, h, _)) => Some((*i, *h)),
        _ => None,
    };
    let mut used = 0.0;
    let mut fit = 0;
    let mut kids = Vec::new();
    for (k, r) in rows.iter().enumerate().skip(top) {
        if used >= h {
            break;
        }
        used += r.height();
        fit += 1;
        let f = &v.status.files[r.file()];
        let press = move |s: &mut State| with(s, id, |v| v.click_stream(k));
        kids.push(match *r {
            SRow::File(i) => {
                let staged = f.section == Section::Staged;
                let partly = paths.contains(f.path.as_str());
                file_head(
                    format!("git-stream-file-{i}"),
                    f.letter,
                    &f.path,
                    v.status.lines(f),
                    v.open(f),
                    Some((staged, partly && !staged)),
                    Some(standing(v, f)),
                    w,
                    lit(k),
                )
                .on_press(move |s: &mut State| with(s, id, |v| v.fold(i)))
                .child(
                    // The checkbox's own press stages the file.
                    el().key(format!("git-stream-check-{i}"))
                        .absolute(6.0, 4.0)
                        .size(26.0, 24.0)
                        .role("checkbox")
                        .label(format!("Stage {}", f.path))
                        .on_press(move |s: &mut State| {
                            with(s, id, |v| {
                                if let Some(f) = v.status.files.get(i).cloned() {
                                    v.toggle(&f);
                                }
                            })
                        }),
                )
            }
            SRow::Note(_) => {
                let d = v.diffs.get(&key_of(f));
                let what = match d {
                    None => "Loading…",
                    Some(d) if d.binary => "binary",
                    Some(_) => "No textual changes",
                };
                row()
                    .key(format!("git-stream-note-{k}"))
                    .w(w)
                    .h(LINE)
                    .px(40.0)
                    .center_y()
                    .on_press(press)
                    .child(label(what, 11.5, p().faint))
            }
            SRow::Hunk(_, hi) => {
                let Some(d) = v.diffs.get(&key_of(f)) else { continue };
                let here = cursor_hunk == Some((r.file(), hi));
                let staged = f.section == Section::Staged;
                let offer = match v.picked_lines() {
                    n if here && n > 0 => Offer::Lines { n, staged },
                    _ if here => Offer::Hunk {
                        staged,
                        discard: !staged && f.section != Section::Untracked,
                    },
                    _ => Offer::None,
                };
                hunk_header(
                    row().key(format!("git-stream-row-{k}")).w(w).h(LINE).on_press(press),
                    &d.hunks[hi].header,
                    lit(k),
                    offer,
                )
            }
            SRow::Line(_, hi, li) => {
                let Some(d) = v.diffs.get(&key_of(f)) else { continue };
                diff_line(
                    row()
                        .key(format!("git-stream-row-{k}"))
                        .w(w)
                        .h(LINE)
                        .center_y()
                        .on_press(press),
                    &d.hunks[hi].lines[li],
                    gw,
                    lit(k),
                    v.focus == Focus::Diff || v.layout == Layout::Stream,
                )
            }
        });
    }
    v.s_fit.set(fit.max(1));
    col.children(kids)
}

/// A commit's files, read only: a header per file and its hunks, from row `top`.
pub fn commit_files(v: &View, id: PaneId, files: &[Changed], w: f32, h: f32) -> El {
    let mut col = rune::col()
        .key("git-commit-files")
        .w(w)
        .h(h)
        .clip_rounded(0.0)
        .on_wheel(move |s: &mut State, ev: WheelEvent, _: &mut Tx| {
            let tab = &mut s.tabs[s.active];
            let Some(v) = tab.pane_mut(id).and_then(|p| p.git.as_deref_mut()) else {
                return false;
            };
            v.wheel += ev.dy;
            let n = (v.wheel / LINE).trunc();
            if n != 0.0 {
                v.wheel -= n * LINE;
                let top = (v.shown_top.get() as isize - n as isize).max(0) as usize;
                v.shown_top.set(top);
            }
            true
        });
    let max_no = files
        .iter()
        .flat_map(|f| {
            f.diff
                .hunks
                .iter()
                .map(|h| (h.old_start + h.old_len).max(h.new_start + h.new_len))
        })
        .max()
        .unwrap_or(1);
    let gw = gutter(max_no);
    let total: usize = files
        .iter()
        .map(|f| 1 + f.diff.hunks.iter().map(|h| 1 + h.lines.len()).sum::<usize>())
        .sum();
    let top = v.shown_top.get().min(total.saturating_sub(1));
    v.shown_top.set(top);
    let mut kids: Vec<El> = Vec::new();
    let mut k = 0usize;
    let mut used = 0.0;
    // Counts a row, keeping it when it is in sight; false once the view is full.
    let mut take = |el: &dyn Fn() -> El, height: f32, kids: &mut Vec<El>| -> bool {
        if k >= top {
            kids.push(el());
            used += height;
        }
        k += 1;
        used < h
    };
    'files: for (fi, f) in files.iter().enumerate() {
        let head = || {
            file_head(
                format!("git-commit-file-{fi}"),
                f.letter,
                &f.path,
                Some((f.diff.added() as u32, f.diff.removed() as u32)),
                true,
                None,
                f.diff.binary.then(|| "binary".to_string()),
                w,
                false,
            )
        };
        if !take(&head, HEAD, &mut kids) {
            break;
        }
        for (hi, hunk) in f.diff.hunks.iter().enumerate() {
            let header = || {
                hunk_header(
                    row().key(format!("git-commit-hunk-{fi}-{hi}")).w(w).h(LINE),
                    &hunk.header,
                    false,
                    Offer::None,
                )
            };
            if !take(&header, LINE, &mut kids) {
                break 'files;
            }
            for (li, line) in hunk.lines.iter().enumerate() {
                let r = || {
                    diff_line(
                        row()
                            .key(format!("git-commit-line-{fi}-{hi}-{li}"))
                            .w(w)
                            .h(LINE)
                            .center_y(),
                        line,
                        gw,
                        false,
                        false,
                    )
                };
                if !take(&r, LINE, &mut kids) {
                    break 'files;
                }
            }
        }
    }
    col = col.children(kids);
    col
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gitview::sample;

    #[test]
    fn the_stream_opens_changed_files_and_folds_staged_ones() {
        let mut v = sample();
        v.layout = Layout::Stream;
        v.rebuild_stream();
        let first = v.stream[0];
        assert_eq!(
            v.status.files[first.file()].section,
            Section::Unstaged,
            "changes come first"
        );
        let staged = v
            .stream
            .iter()
            .filter(|r| matches!(r, SRow::File(i) if v.status.files[*i].section == Section::Staged))
            .count();
        assert_eq!(staged, v.status.count(Section::Staged));
        assert!(
            !v.stream
                .iter()
                .any(|r| !matches!(r, SRow::File(_)) && v.status.files[r.file()].section == Section::Staged),
            "staged files start folded"
        );
        let i = v.stream[0].file();
        v.fold(i);
        assert_eq!(
            v.stream[1],
            SRow::File(v.stream[1].file()),
            "folded: only headers left at the top"
        );
    }

    #[test]
    fn space_in_the_stream_stages_the_picked_lines() {
        let mut v = sample();
        v.layout = Layout::Stream;
        v.rebuild_stream();
        let at = v
            .stream
            .iter()
            .position(|r| matches!(r, SRow::Line(i, h, l) if v.diffs[&key_of(&v.status.files[*i])].hunks[*h].lines[*l].kind == Kind::Added))
            .expect("an added line");
        v.s_cursor = at;
        v.on_key(&KeyEvent {
            key: Key::Text("v".into()),
            mods: Default::default(),
        });
        v.on_key(&KeyEvent {
            key: Key::Text("j".into()),
            mods: Default::default(),
        });
        assert_eq!(v.picked_lines(), 2);
        v.on_key(&KeyEvent {
            key: Key::Text(" ".into()),
            mods: Default::default(),
        });
        assert_eq!(v.toast.as_ref().unwrap().text, "Staged the selection");
        assert_eq!(v.s_anchor, None);
    }

    #[test]
    fn the_cursor_stays_in_sight() {
        let rows = vec![SRow::Line(0, 0, 0); 100];
        assert_eq!(top_for(&rows, 0, 5, 200.0), 0);
        let top = top_for(&rows, 0, 50, 200.0);
        assert!(top > 0 && top <= 50);
        assert_eq!(top_for(&rows, 40, 10, 200.0), 10);
    }
}
