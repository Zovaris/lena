//! Drawing the git view. Its header lives in the pane's caption ([`caption`]): the branch, how
//! far it is from its upstream, the upstream, the pull request with its checks, and the layout
//! button. Under it, Changes in its list layout is a file column (the view switch, the staged
//! and changed files, the commit box with Pull and Push) beside the selected file's diff,
//! unified or side by side when the diff is at least 1000 points wide; in its stream layout
//! the files run in one scroll over a pinned commit row. A 28-point key row closes every view.
//! Only the rows in sight are built, so a long diff costs no more per frame than a short one.

use rune::{El, TextEdit, Tx, WheelEvent, el, row, text};

use super::git::{File, Section};
use super::look::{
    CHAR_W, LINE, Offer, code, counts, diff_line, glyph, gutter, hunk_header, keep_in_sight, label, letter_ink,
    shown_letter, small_code, strong,
};
use super::{Commit, Focus, Layout, Mode, Pair, Row, SUBJECT_HARD, SUBJECT_SOFT, View, glyphs, prs, states, stream};
use crate::State;
use crate::chrome::controls::{CONTROL_H, RADIUS, Segment, button, field, hint, keycap, segmented};
use crate::chrome::{icons, mono, ui};
use crate::panes::{PaneId, Rect};
use crate::pr::{Checks, State as PrState};
use crate::theme::{Rgb, color, p};

/// The key row's height.
pub const KEYS: f32 = 28.0;
/// The row holding the view switch at the top of the column.
const SWITCH_ROW: f32 = 42.0;
const TITLE_ROW: f32 = 28.0;
const FILE_ROW: f32 = 28.0;
const DIFF_HEAD: f32 = 36.0;
/// The file column, and its width in a narrow pane.
pub const COLUMN: f32 = 276.0;
pub const COLUMN_NARROW: f32 = 224.0;
/// Below this pane width the column narrows and the diff drops its folders and mode control.
pub const NARROW: f32 = 760.0;
/// Narrowest diff that goes side by side: two columns of about 58 characters and numbers.
pub const SPLIT_MIN: f32 = 1000.0;
/// The commit box's message field, and the stream's pinned commit row.
const MESSAGE_H: f32 = 76.0;
const COMMIT_ROW: f32 = 46.0;

/// Runs `f` on the git view in pane `id` of the active tab, focusing that pane.
pub fn with(s: &mut State, id: PaneId, f: impl FnOnce(&mut View)) {
    let tab = &mut s.tabs[s.active];
    tab.layout.focus = id;
    if let Some(v) = tab.pane_mut(id).and_then(|p| p.git.as_deref_mut()) {
        f(v);
    }
}

/// [`with`], then hands what the view asked for (a pane to open, text to copy) to the app.
pub fn with_tx(s: &mut State, tx: &mut Tx, id: PaneId, f: impl FnOnce(&mut View)) {
    with(s, id, f);
    super::serve(s, tx);
}

/// The width of the file column in a pane `w` wide.
pub fn column_w(w: f32) -> f32 {
    if w < NARROW { COLUMN_NARROW } else { COLUMN }.min(w * 0.5)
}

/// The view of pane `id` at `rect` in the body, dimmed with `dim` while another pane has focus.
pub fn view(v: &View, id: PaneId, rect: Rect, dim: Option<Rgb>) -> El {
    let [x, y, w, h] = rect;
    let body_h = (h - KEYS).max(0.0);
    let body = match states::page(v, id, w, body_h) {
        Some(page) => page,
        None => match v.mode {
            Mode::Changes if v.loaded && v.status.files.is_empty() => {
                two(v, id, w, body_h, states::clean, states::last_commit)
            }
            Mode::Changes if v.layout == Layout::Stream => stream_layout(v, id, w, body_h),
            Mode::Changes => two(v, id, w, body_h, files_column, diff),
            Mode::History => two(v, id, w, body_h, history_column, states::last_commit),
            Mode::Prs => two(v, id, w, body_h, prs::list, prs::detail),
        },
    };
    let mut root = rune::col()
        .key(format!("pane-{id}"))
        .absolute(x, y)
        .size(w, h)
        .clip_rounded(0.0)
        // A press anywhere on the view focuses it, so ⌘W and the other pane shortcuts reach it.
        .on_press(move |s: &mut State| s.tabs[s.active].layout.focus = id)
        .child(body)
        .child(key_row(v, id, w));
    root = root.children(v.toast.as_ref().map(|t| toast(&t.text, t.ok, w, h)));
    root = root.children(v.confirm.as_ref().map(|c| confirm(&c.question, id, w, h)));
    root = root.children(v.help.then(|| help(v, id, w, h)));
    if let Some(surface) = dim {
        root = root.child(
            el().key(format!("dim-{id}"))
                .absolute(0.0, 0.0)
                .size(w, h)
                .fill(color(surface).alpha(0.4)),
        );
    }
    root
}

type Part = fn(&View, PaneId, f32, f32) -> El;

/// The column on the left and a panel on the right, a hairline between them.
fn two(v: &View, id: PaneId, w: f32, h: f32, left: Part, right: Part) -> El {
    let cw = column_w(w);
    let rw = (w - cw - 1.0).max(0.0);
    row()
        .key(format!("git-body-{id}"))
        .w(w)
        .h(h)
        .child(left(v, id, cw, h))
        .child(el().w(1.0).h(h).fill(color(p().line)))
        .child(right(v, id, rw, h))
}

/// The view switch: Changes, History, Pull requests, with their counts.
pub fn switch(v: &View, id: PaneId) -> El {
    let seg = |key: &str, label: &str, count: Option<usize>, mode: super::Mode| Segment {
        key: key.into(),
        label: label.into(),
        count,
        on: v.mode == mode,
        disabled: false,
        press: Box::new(move |s: &mut State| with(s, id, |v| v.set_mode(mode))),
    };
    let changes = v.loaded.then_some(v.status.files.len());
    let prs = v.prs.as_ref().map(|l| l.len()).filter(|_| v.gh == super::Gh::Ready);
    segmented(
        "git-switch",
        vec![
            seg("git-switch-changes", "Changes", changes, Mode::Changes),
            seg("git-switch-history", "History", None, Mode::History),
            seg("git-switch-prs", "Pull requests", prs, Mode::Prs),
        ],
    )
}

/// The column's top: the view switch in the list layout.
pub fn column_top(v: &View, id: PaneId, w: f32) -> Option<El> {
    (v.layout == Layout::List).then(|| {
        row()
            .key("git-switch-row")
            .w(w)
            .h(SWITCH_ROW)
            .px(8.0)
            .center_y()
            .child(switch(v, id))
    })
}

/// One line of the file lists as drawn: a list's title, or a file.
enum Entry {
    /// Staged, or Changes (changed and untracked together), and how many.
    Title(bool, usize),
    File(usize),
}

fn entries(v: &View) -> Vec<Entry> {
    let mut out = Vec::new();
    let staged: Vec<usize> = (0..v.status.files.len())
        .filter(|&i| v.status.files[i].section == Section::Staged)
        .collect();
    let changed: Vec<usize> = (0..v.status.files.len())
        .filter(|&i| v.status.files[i].section != Section::Staged)
        .collect();
    for (is_staged, list) in [(true, staged), (false, changed)] {
        if list.is_empty() {
            continue;
        }
        out.push(Entry::Title(is_staged, list.len()));
        out.extend(list.into_iter().map(Entry::File));
    }
    out
}

/// The file column: the switch, the lists, and the commit box under them.
fn files_column(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let top = column_top(v, id, w);
    let top_h = if top.is_some() { SWITCH_ROW } else { 0.0 };
    let commit_h = commit_box_h();
    let list_h = (h - top_h - commit_h).max(0.0);
    rune::col()
        .key("git-files-column")
        .w(w)
        .h(h)
        .children(top)
        .child(files(v, id, w, list_h))
        .child(commit_box(v, id, w))
}

fn files(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let list = entries(v);
    let fit = ((h - 4.0) / FILE_ROW).floor().max(1.0) as usize;
    v.files_fit.set(fit);
    let at = list
        .iter()
        .position(|e| matches!(e, Entry::File(i) if *i == v.sel))
        .unwrap_or(0);
    // Keep the list's title in sight above its first file.
    let want_top = at.saturating_sub(usize::from(at > 0 && matches!(list[at - 1], Entry::Title(..))));
    let last_top = list.len().saturating_sub(fit);
    let top = if v.files_follow.get() {
        keep_in_sight(v.files_top.get(), at, fit).min(last_top).min(want_top)
    } else {
        v.files_top.get().min(last_top)
    };
    v.files_top.set(top);
    let focused = v.focus == Focus::Files;
    let lines = list.len();
    let mut col = rune::col()
        .key("git-files")
        .w(w)
        .h(h)
        .px(4.0)
        .clip_rounded(0.0)
        .on_wheel(move |s: &mut State, ev: WheelEvent, _: &mut Tx| {
            let tab = &mut s.tabs[s.active];
            let Some(v) = tab.pane_mut(id).and_then(|p| p.git.as_deref_mut()) else {
                return false;
            };
            v.wheel += ev.dy;
            let rows = (v.wheel / FILE_ROW).trunc();
            if rows != 0.0 {
                v.wheel -= rows * FILE_ROW;
                v.scroll_files(-(rows as isize), lines);
            }
            true
        });
    if !v.loaded {
        col = col.child(label("Reading the repository…", 12.0, p().faint).px(12.0).pt(12.0));
    }
    let inner = w - 8.0;
    for entry in list.iter().skip(top).take(fit) {
        col = col.child(match *entry {
            Entry::Title(staged, n) => {
                let (title, action, key) = if staged {
                    ("Staged", "Unstage all", "git-title-staged")
                } else {
                    ("Changes", "Stage all", "git-title-changes")
                };
                row()
                    .key(key)
                    .w(inner)
                    .h(TITLE_ROW)
                    .px(6.0)
                    .gap(6.0)
                    .center_y()
                    .child(strong(title, 12.0, p().fg))
                    .child(label(n.to_string(), 11.5, p().faint))
                    .child(el().grow(1.0))
                    .child(
                        label(action, 11.5, p().dim)
                            .key(format!("{key}-all"))
                            .px(4.0)
                            .h(20.0)
                            .radius(4.0)
                            .hover(color(p().hover))
                            .role("button")
                            .on_press(move |s: &mut State| with(s, id, |v| v.stage_all(!staged))),
                    )
            }
            Entry::File(i) => file_row(v, id, i, inner, focused, w >= COLUMN),
        });
    }
    col
}

fn file_row(v: &View, id: PaneId, i: usize, w: f32, focused: bool, folders: bool) -> El {
    let f = &v.status.files[i];
    let selected = i == v.sel;
    let (dir, name) = match f.path.rsplit_once('/') {
        Some((d, n)) => (Some(d), n),
        None => (None, f.path.as_str()),
    };
    let mut r = row()
        .key(format!("git-file-{i}"))
        .w(w)
        .h(FILE_ROW)
        .px(6.0)
        .gap(8.0)
        .center_y()
        .radius(RADIUS)
        .hover(color(p().hover))
        .label(format!("{} {}", shown_letter(f.letter), f.path))
        .on_press(move |s: &mut State| with(s, id, |v| v.click_file(i)))
        .child(code(shown_letter(f.letter).to_string(), letter_ink(f.letter)).w(CHAR_W * 1.4))
        .child(
            text(name.to_string())
                .font(ui(12.5, 400.0))
                .color(color(p().fg))
                .max_lines(1)
                .shrink(),
        )
        .children(dir.filter(|_| folders).map(|d| {
            text(d.to_string())
                .font(ui(11.5, 400.0))
                .color(color(p().faint))
                .truncate_head()
                .shrink()
        }))
        .child(el().grow(1.0))
        .children(v.status.lines(f).map(|(a, r)| counts(a, r)));
    if selected {
        r = r.fill(color(if focused { p().raised } else { p().hover }));
    }
    r
}

/// The selected file's diff: a header with its path, counts, where it stands and the mode
/// control, then the lines in sight.
fn diff(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let mut col = rune::col().key("git-diff").w(w).h(h).clip_rounded(0.0).on_wheel(
        move |s: &mut State, ev: WheelEvent, _: &mut Tx| {
            let tab = &mut s.tabs[s.active];
            let Some(v) = tab.pane_mut(id).and_then(|p| p.git.as_deref_mut()) else {
                return false;
            };
            v.wheel += ev.dy;
            let rows = (v.wheel / LINE).trunc();
            if rows != 0.0 {
                v.wheel -= rows * LINE;
                v.scroll(-(rows as isize));
            }
            true
        },
    );
    let Some(file) = v.file() else {
        return col.child(label("No changes", 12.0, p().faint).px(12.0).pt(12.0));
    };
    let Some((_, d)) = &v.diff else {
        return col
            .child(diff_head(v, id, file, None, w))
            .child(label("Loading…", 12.0, p().faint).px(12.0).pt(10.0));
    };
    let split = v.split && w >= SPLIT_MIN;
    col = col.child(diff_head(v, id, file, Some(d.hunks.len()), w));
    if d.binary {
        return col.child(
            row()
                .key("git-binary")
                .px(12.0)
                .pt(12.0)
                .gap(6.0)
                .child(glyph(&icons::FILE_DIFF, 13.0, p().faint))
                .child(label("binary", 12.0, p().faint)),
        );
    }
    if d.hunks.is_empty() {
        return col.child(label("No textual changes", 12.0, p().faint).px(12.0).pt(12.0));
    }
    let lines_h = h - DIFF_HEAD;
    let fit = (lines_h / LINE).floor().max(1.0) as usize;
    v.diff_fit.set(fit);
    let max_no = d
        .hunks
        .iter()
        .map(|h| (h.old_start + h.old_len).max(h.new_start + h.new_len))
        .max()
        .unwrap_or(1);
    let gw = gutter(max_no);
    let focused = v.focus == Focus::Diff;
    let range = v.anchor.map(|a| (a.min(v.cursor), a.max(v.cursor)));
    let lit = |i: usize| i == v.cursor || range.is_some_and(|(a, b)| (a..=b).contains(&i));
    let len = if split { v.pairs.len() } else { v.rows.len() };
    let cursor_at = if split { cursor_pair(v).unwrap_or(0) } else { v.cursor };
    let top = if v.follow.get() {
        // A little room below the cursor, as an editor keeps.
        let margin = 3.min(fit / 4);
        let want = keep_in_sight(v.diff_top.get(), cursor_at, fit.saturating_sub(margin).max(1));
        want.min(len.saturating_sub(fit))
    } else {
        v.diff_top.get().min(len.saturating_sub(1))
    };
    v.diff_top.set(top);
    let staged = file.section == Section::Staged;
    let cursor_hunk = v.rows.get(v.cursor).map(|r| r.hunk);
    let offer = |hunk: usize| match v.picked_lines() {
        _ if !focused || cursor_hunk != Some(hunk) => Offer::None,
        0 => Offer::Hunk {
            staged,
            discard: !staged && file.section != Section::Untracked,
        },
        n => Offer::Lines { n, staged },
    };
    let mut lines = rune::col().key("git-lines").w(w).h(lines_h).clip_rounded(0.0);
    if split {
        let half = ((w - 1.0) / 2.0).floor();
        for (k, pair) in v.pairs.iter().enumerate().skip(top).take(fit) {
            let row_of = |line: Option<usize>| line.and_then(|l| v.row_of(pair.hunk, Some(l)));
            let on = !pair.header && [pair.left, pair.right].into_iter().any(|l| row_of(l).is_some_and(lit));
            let target = row_of(pair.right.or(pair.left));
            lines = lines.child(pair_row(
                v,
                id,
                k,
                pair,
                half,
                gw,
                on && focused,
                target,
                offer(pair.hunk),
            ));
        }
    } else {
        for (i, r) in v.rows.iter().enumerate().skip(top).take(fit) {
            lines = lines.child(unified_row(v, id, i, *r, w, gw, lit(i), focused, offer(r.hunk)));
        }
    }
    if d.truncated {
        lines = lines.child(
            label("Diff cut short: it is too long to show whole", 11.0, p().faint)
                .px(12.0)
                .pt(4.0),
        );
    }
    col.child(lines)
}

/// The side-by-side row holding the cursor.
fn cursor_pair(v: &View) -> Option<usize> {
    let r = v.rows.get(v.cursor)?;
    v.pairs.iter().position(|p| {
        p.hunk == r.hunk
            && (r.line.is_none() && p.header || r.line.is_some() && (p.left == r.line || p.right == r.line))
    })
}

/// Where a file stands, as the diff's header says it.
fn standing(f: &File) -> &'static str {
    match f.section {
        Section::Staged => "staged",
        Section::Unstaged => "not staged",
        Section::Untracked => "untracked",
    }
}

fn diff_head(v: &View, id: PaneId, f: &File, hunks: Option<usize>, w: f32) -> El {
    let path = match &f.orig {
        Some(orig) => format!("{orig} → {}", f.path),
        None => f.path.clone(),
    };
    let (dir, name) = match path.rsplit_once('/') {
        Some((d, n)) => (format!("{d}/"), n.to_string()),
        None => (String::new(), path.clone()),
    };
    let what = match hunks {
        Some(1) => format!("{} · 1 hunk", standing(f)),
        Some(n) => format!("{} · {n} hunks", standing(f)),
        None => standing(f).to_string(),
    };
    let wide = w >= SPLIT_MIN;
    let narrow = w < NARROW - COLUMN;
    let split_on = v.split && wide;
    // A press picks its mode rather than flipping it.
    let mode = |key: &str, title: &str, on: bool, disabled: bool, split: bool| Segment {
        key: key.into(),
        label: title.into(),
        count: None,
        on,
        disabled,
        press: Box::new(move |s: &mut State| with(s, id, |v| v.split = split)),
    };
    let modes = vec![
        mode("git-mode-unified", "Unified", !split_on, false, false),
        mode("git-mode-split", "Side by side", split_on, !wide, true),
    ];
    row()
        .key("git-diff-head")
        .w(w)
        .h(DIFF_HEAD)
        .pl(12.0)
        .pr(6.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .child(
            row()
                .shrink()
                .child(
                    text(dir)
                        .font(mono(12.5, 400.0))
                        .color(color(p().faint))
                        .truncate_head()
                        .shrink(),
                )
                .child(text(name).font(mono(12.5, 500.0)).color(color(p().fg)).max_lines(1)),
        )
        .children(v.status.lines(f).map(|(a, r)| counts(a, r)))
        .child(label(what, 11.5, p().faint))
        .child(el().grow(1.0))
        .children(
            (v.split && !wide && !narrow)
                .then(|| label("Side by side needs 1000 pt; showing unified", 11.5, p().faint).key("git-split-note")),
        )
        .children((!narrow).then(|| segmented("git-mode", modes)))
}

#[allow(clippy::too_many_arguments)]
fn unified_row(v: &View, id: PaneId, i: usize, r: Row, w: f32, gw: f32, lit: bool, focused: bool, offer: Offer) -> El {
    let Some((_, d)) = &v.diff else { return el() };
    let hunk = &d.hunks[r.hunk];
    let press = move |s: &mut State| with(s, id, |v| v.click_row(i));
    let base = row()
        .key(format!("git-row-{i}"))
        .w(w)
        .h(LINE)
        .center_y()
        .on_press(press);
    let Some(l) = r.line else {
        return hunk_header(base, &hunk.header, lit && focused, offer);
    };
    diff_line(base, &hunk.lines[l], gw, lit, focused)
}

#[allow(clippy::too_many_arguments)]
fn pair_row(
    v: &View,
    id: PaneId,
    k: usize,
    pair: &Pair,
    half: f32,
    gw: f32,
    lit: bool,
    target: Option<usize>,
    offer: Offer,
) -> El {
    let Some((_, d)) = &v.diff else { return el() };
    let hunk = &d.hunks[pair.hunk];
    let mut base = row().key(format!("git-pair-{k}")).h(LINE).center_y();
    if let Some(i) = target {
        base = base.on_press(move |s: &mut State| with(s, id, |v| v.click_row(i)));
    }
    if pair.header {
        let header_row = v.row_of(pair.hunk, None);
        let on = header_row == Some(v.cursor) && v.focus == Focus::Diff;
        if let Some(i) = header_row {
            base = base.on_press(move |s: &mut State| with(s, id, |v| v.click_row(i)));
        }
        return hunk_header(base.w(half * 2.0 + 1.0), &hunk.header, on, offer);
    }
    let side = |line: Option<usize>, old: bool| {
        let mut cell = row().w(half).h(LINE).center_y().clip_rounded(0.0);
        if let Some(l) = line {
            let line = &hunk.lines[l];
            let (tint, _, ink) = super::look::look(line.kind);
            cell = cell
                .child(super::look::number(if old { line.old } else { line.new }, gw))
                .child(super::look::content(line, ink, tint));
            if let Some(t) = tint {
                cell = cell.fill(color(t).alpha(if lit { 0.22 } else { 0.12 }));
            }
        } else {
            cell = cell.fill(color(p().bar));
        }
        cell
    };
    base.child(side(pair.left, true))
        .child(el().w(1.0).h(LINE).fill(color(p().line)))
        .child(side(pair.right, false))
}

/// History's column: the switch and the recent commits.
fn history_column(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let top = column_top(v, id, w);
    let mut col = rune::col()
        .key("git-history")
        .w(w)
        .h(h)
        .px(4.0)
        .clip_rounded(0.0)
        .children(top);
    if v.log.is_empty() {
        return col.child(label("No commits yet", 12.0, p().faint).px(8.0).pt(8.0));
    }
    let now = v.now();
    for (i, c) in v.log.iter().enumerate().take(((h - SWITCH_ROW) / FILE_ROW) as usize) {
        col = col.child(
            commit_row(c, i, i == v.log_sel, now, w - 8.0)
                .on_press(move |s: &mut State| with(s, id, |v| v.select_commit(i))),
        );
    }
    col
}

/// A commit in a list: its hash, subject and age.
pub fn commit_row(c: &super::git::Commit, i: usize, on: bool, now: i64, w: f32) -> El {
    let mut r = row()
        .key(format!("git-log-{i}"))
        .w(w)
        .h(FILE_ROW - 2.0)
        .px(6.0)
        .gap(8.0)
        .center_y()
        .radius(RADIUS)
        .hover(color(p().hover))
        .child(small_code(c.hash.clone(), p().faint))
        .child(
            text(c.subject.clone())
                .font(ui(12.0, 400.0))
                .color(color(p().fg))
                .max_lines(1)
                .shrink()
                .grow(1.0),
        )
        .child(label(super::gh::age(now - c.time), 11.5, p().faint));
    if on {
        r = r.fill(color(p().raised));
    }
    r
}

/// How tall the commit box is: its field, the commit button, Pull and Push, and padding.
fn commit_box_h() -> f32 {
    8.0 + MESSAGE_H + 8.0 + CONTROL_H + 8.0 + CONTROL_H + 10.0
}

/// The count on the first line against the length it should keep to.
fn subject_hint(message: &str) -> (String, Rgb) {
    let n = message.lines().next().unwrap_or("").chars().count();
    let limit = if n <= SUBJECT_SOFT { SUBJECT_SOFT } else { SUBJECT_HARD };
    let ink = if n > SUBJECT_HARD { p().warn } else { p().faint };
    (format!("{n}/{limit}"), ink)
}

/// What the commit button says and whether it can commit.
fn commit_label(v: &View, short: bool) -> (String, bool) {
    let amend = v.commit.as_ref().is_some_and(|c| c.amend);
    let n = v.status.count(Section::Staged);
    if amend {
        return ("Amend last commit".into(), true);
    }
    let text = match (n, short) {
        (0, _) => "Nothing staged".to_string(),
        (1, true) => "Commit 1 file".into(),
        (n, true) => format!("Commit {n} files"),
        (1, false) => "Commit 1 staged file".into(),
        (n, false) => format!("Commit {n} staged files"),
    };
    (text, n > 0)
}

/// Pull and Push, with how many commits each moves and their keys.
fn pull_push(v: &View, id: PaneId, compact: bool) -> (El, El) {
    let st = &v.status;
    let busy = v.busy;
    let count = |n: u32| if n > 0 { format!(" {n}") } else { String::new() };
    let (pull, push) = if compact {
        (count(st.behind).trim().to_string(), count(st.ahead).trim().to_string())
    } else {
        (format!("Pull{}", count(st.behind)), format!("Push{}", count(st.ahead)))
    };
    let mut pull = button(
        "git-pull",
        if busy == Some("Pulling") {
            "Pulling…".into()
        } else {
            pull
        },
    )
    .icon(&icons::ARROW_DOWN)
    .keycap("p")
    .disabled(busy.is_some());
    let mut push = button(
        "git-push",
        if busy == Some("Pushing") {
            "Pushing…".into()
        } else {
            push
        },
    )
    .icon(&icons::ARROW_UP)
    .keycap("P")
    .disabled(busy.is_some());
    if !compact {
        (pull, push) = (pull.grow(), push.grow());
    }
    (
        pull.build().on_press(move |s: &mut State| with(s, id, View::pull)),
        push.build().on_press(move |s: &mut State| with(s, id, View::push)),
    )
}

/// The commit box under the file list: the message (summary with its count, then the
/// description), the commit button, then Pull and Push.
fn commit_box(v: &View, id: PaneId, w: f32) -> El {
    let editing = v.commit.is_some();
    let c: &Commit = v.commit.as_ref().unwrap_or(&v.draft);
    let inner = w - 16.0;
    let message = c.message();
    let (hint_text, hint_ink) = subject_hint(message);
    let summary: El = if editing && !message.is_empty() {
        message_lines(&c.edit, inner - 60.0, 4)
    } else {
        let first = message.lines().next().unwrap_or("");
        let rest = message.split_once('\n').map_or("", |(_, r)| r.trim());
        let caret = editing.then(|| el().key("git-commit-caret").size(1.0, 15.0).fill(color(p().fg)));
        rune::col()
            .gap(3.0)
            .child(
                row().children(caret).child(
                    text(if first.is_empty() {
                        if c.amend { "Keep the last message" } else { "Summary" }.to_string()
                    } else {
                        first.to_string()
                    })
                    .font(ui(12.5, 400.0))
                    .color(color(if first.is_empty() { p().faint } else { p().fg }))
                    .max_lines(2),
                ),
            )
            .child(
                text(if rest.is_empty() {
                    "Description".to_string()
                } else {
                    rest.to_string()
                })
                .font(ui(12.0, 400.0))
                .color(color(if rest.is_empty() { p().faint } else { p().dim }))
                .max_lines(2),
            )
    };
    let message_field = field("git-commit-field", editing)
        .w(inner)
        .h(MESSAGE_H)
        .py(8.0)
        .gap(8.0)
        .label("Commit message")
        .on_press(move |s: &mut State| with(s, id, View::open_commit))
        .child(summary.shrink().grow(1.0).h_full())
        .children((!message.is_empty()).then(|| {
            small_code(hint_text, hint_ink)
                .key("git-commit-length")
                .help("First line length: aim for 50, at most 72")
        }));
    let (what, ok) = commit_label(v, false);
    let commit = button("git-commit-button", what)
        .primary()
        .keycap("⌘↵")
        .disabled(!ok)
        .grow()
        .build()
        .on_press(move |s: &mut State| with(s, id, View::send_commit));
    let (pull, push) = pull_push(v, id, false);
    rune::col()
        .key("git-commit")
        .w(w)
        .px(8.0)
        .pt(8.0)
        .pb(10.0)
        .gap(8.0)
        .child(message_field)
        .child(row().w(inner).child(commit))
        .child(row().w(inner).gap(8.0).child(pull).child(push))
}

/// The stream layout: the files in one scroll, the commit row pinned under them.
fn stream_layout(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let list_h = (h - COMMIT_ROW).max(0.0);
    let editing = v.commit.is_some();
    let c: &Commit = v.commit.as_ref().unwrap_or(&v.draft);
    let message = c.message();
    let (hint_text, hint_ink) = subject_hint(message);
    let body = if editing && !message.is_empty() {
        message_lines(&c.edit, w - 420.0, 1)
    } else {
        let caret = editing.then(|| el().key("git-commit-caret").size(1.0, 15.0).fill(color(p().fg)));
        row().children(caret).child(
            text(if message.is_empty() {
                "Commit message".to_string()
            } else {
                message.lines().next().unwrap_or("").to_string()
            })
            .font(ui(12.5, 400.0))
            .color(color(if message.is_empty() { p().faint } else { p().fg }))
            .max_lines(1),
        )
    };
    let input = field("git-commit-field", editing)
        .h(CONTROL_H + 4.0)
        .gap(8.0)
        .center_y()
        .grow(1.0)
        .label("Commit message")
        .on_press(move |s: &mut State| with(s, id, View::open_commit))
        .child(body.shrink().grow(1.0))
        .children((!message.is_empty()).then(|| small_code(hint_text, hint_ink).key("git-commit-length")));
    let (what, ok) = commit_label(v, true);
    let commit = button("git-commit-button", what)
        .primary()
        .keycap("⌘↵")
        .disabled(!ok)
        .build()
        .on_press(move |s: &mut State| with(s, id, View::send_commit));
    let (pull, push) = pull_push(v, id, true);
    rune::col()
        .key(format!("git-body-{id}"))
        .w(w)
        .h(h)
        .child(stream::view(v, id, w, list_h))
        .child(
            row()
                .key("git-commit")
                .w(w)
                .h(COMMIT_ROW)
                .px(12.0)
                .gap(8.0)
                .center_y()
                .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
                .child(input)
                .child(commit)
                .child(pull)
                .child(push),
        )
}

/// Lines of the message a box shows at once, the caret's among them.
const MESSAGE_CHAR_W: f32 = 6.6;

/// The lines of `edit` in sight (at most `most`), each as its text with the selection marked
/// and the caret drawn where it is. A line too long for `w` keeps its end before the caret in
/// sight.
fn message_lines(edit: &TextEdit, w: f32, most: usize) -> El {
    let text = edit.text.as_str();
    let (a, b) = edit.range();
    let caret = edit.focus.min(text.len());
    let mut starts = vec![0];
    starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    let caret_line = starts.iter().rposition(|&s| s <= caret).unwrap_or(0);
    let first = caret_line
        .saturating_sub(most - 1)
        .min(starts.len().saturating_sub(most));
    let fit = ((w / MESSAGE_CHAR_W) as usize).max(8);
    let piece = |s: &str, ink: Rgb| text_el(s, ink);
    let mut col = rune::col().w_full().gap(1.0);
    for (n, &start) in starts.iter().enumerate().skip(first).take(most) {
        let end = starts.get(n + 1).map_or(text.len(), |&next| next - 1);
        let clip = |i: usize| i.clamp(start, end);
        let (sa, sb) = (clip(a), clip(b));
        let mut from = start;
        if n == caret_line {
            let before = text[start..caret].chars().count();
            if before > fit {
                from = text[start..caret]
                    .char_indices()
                    .nth(before - fit)
                    .map_or(caret, |(i, _)| start + i);
            }
        }
        let ink = if n == 0 { p().fg } else { p().dim };
        let mut line = row()
            .key(format!("git-commit-line-{n}"))
            .w_full()
            .h(16.0)
            .center_y()
            .clip_rounded(0.0);
        if from > start {
            line = line.child(piece("…", p().faint));
        }
        let cursor = || {
            el().key("git-commit-caret")
                .size(1.0, 15.0)
                .fill(color(p().fg))
                .ime_cursor()
        };
        let sel_from = sa.max(from);
        line = line.child(piece(&text[from..sel_from.max(from)], ink));
        if n == caret_line && caret == sel_from {
            line = line.child(cursor());
        }
        if sb > sel_from {
            line = line.child(el().fill(color(p().selection)).child(piece(&text[sel_from..sb], ink)));
        }
        if n == caret_line && caret == sb && sb != sel_from {
            line = line.child(cursor());
        }
        line = line.child(piece(&text[sb.max(from)..end], ink));
        col = col.child(line);
    }
    col
}

fn text_el(s: &str, ink: Rgb) -> El {
    text(s.to_string()).font(ui(12.5, 400.0)).color(color(ink)).max_lines(1)
}

/// The key row: the keys of what has focus, the view switch first in the stream layout, and
/// "all keys" at the end.
fn key_row(v: &View, id: PaneId, w: f32) -> El {
    let keys = states::keys(v);
    let mut r = row()
        .key("git-keys")
        .w(w)
        .h(KEYS)
        .px(12.0)
        .gap(14.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
        .fill(color(p().bar));
    if v.layout == Layout::Stream && states::page(v, id, w, 0.0).is_none() {
        r = r.child(switch(v, id).h(CONTROL_H - 4.0));
    }
    for (k, what) in keys {
        r = r.child(hint(k, what));
    }
    r.child(el().grow(1.0)).child(hint("?", "all keys"))
}

/// The parts of the caption the git view fills in: after the program, the branch, ahead and
/// behind, and the upstream; before the position, the pull request with its checks and the
/// layout button. `None` until there is a branch to show, so the caption keeps the folder.
pub fn caption(v: &View, id: PaneId, focused: bool) -> Option<(Vec<El>, Vec<El>)> {
    if v.health != super::Health::Ready || !v.loaded {
        return None;
    }
    let pal = p();
    let st = &v.status;
    let soft = if focused { pal.dim } else { pal.faint };
    let branch = st.branch.clone().unwrap_or_else(|| format!("detached at {}", st.oid));
    let mono12 = |s: String, ink: Rgb| text(s).font(mono(12.0, 400.0)).color(color(ink)).max_lines(1);
    let mut left = vec![mono12(branch, if focused { pal.fg } else { pal.dim }).key(format!("caption-branch-{id}"))];
    if st.ahead > 0 {
        left.push(
            row()
                .gap(2.0)
                .center_y()
                .child(glyph(&icons::ARROW_UP, 11.0, soft))
                .child(mono12(st.ahead.to_string(), soft)),
        );
    }
    if st.behind > 0 {
        left.push(
            row()
                .gap(2.0)
                .center_y()
                .child(glyph(&icons::ARROW_DOWN, 11.0, pal.warn))
                .child(mono12(st.behind.to_string(), pal.warn)),
        );
    }
    match &st.upstream {
        Some(up) => left.push(
            text(up.clone())
                .font(mono(12.0, 400.0))
                .color(color(pal.faint))
                .truncate_head()
                .shrink(),
        ),
        None if st.branch.is_some() => left.push(mono12("no upstream".into(), pal.faint)),
        None => {}
    }
    if let Some(wt) = &v.worktree {
        left.push(
            row()
                .gap(4.0)
                .center_y()
                .child(glyph(&icons::FOLDER_GIT, 12.0, pal.faint))
                .child(mono12(wt.clone(), pal.faint)),
        );
    }
    let mut right = Vec::new();
    if let Some(pr) = v.pr.filter(|_| v.gh == super::Gh::Ready) {
        let open = pr.state == PrState::Open;
        let (mark, ink) = match pr.checks {
            _ if !open => (None, pal.faint),
            Checks::None => (None, soft),
            Checks::Passing => (Some(&icons::CIRCLE_CHECK), soft),
            Checks::Pending => (Some(&icons::CIRCLE_DASHED), pal.warn),
            Checks::Failing => (Some(&icons::CIRCLE_X), pal.warn),
        };
        let checks = match v
            .own
            .as_deref()
            .filter(|d| d.number == pr.number && !d.checks.is_empty())
        {
            Some(d) if open => format!("{}/{} checks", d.passed(), d.checks.len()),
            _ => pr.status().to_string(),
        };
        right.push(
            row()
                .key("git-pr")
                .gap(5.0)
                .center_y()
                .help(pr.summary())
                .label(pr.summary())
                .child(glyph(&icons::GIT_PULL_REQUEST, 12.0, soft))
                .child(mono12(format!("#{}", pr.number), soft))
                .children(mark.map(|g| glyph(g, 12.0, ink)))
                .child(mono12(checks, ink)),
        );
    }
    if let Some(busy) = v.busy {
        right.push(
            row()
                .gap(5.0)
                .center_y()
                .child(
                    rune::icon(&icons::LOADER_CIRCLE, 11.0)
                        .key("git-busy")
                        .color(color(pal.faint))
                        .looping(rune::LoopSpec::rotation(1.0)),
                )
                .child(label(format!("{busy}…"), 11.5, soft)),
        );
    }
    if v.mode == Mode::Changes {
        let (g, name) = match v.layout {
            Layout::List => (&glyphs::ROWS, "Show the changes as one stream (L)"),
            Layout::Stream => (&glyphs::COLUMNS, "Show the changes as a list beside the diff (L)"),
        };
        right.push(
            el().key(format!("git-layout-{id}"))
                .size(20.0, 18.0)
                .center()
                .radius(4.0)
                .hover(color(pal.raised))
                .role("button")
                .label(name)
                .help(name)
                .on_press(move |s: &mut State| with(s, id, View::toggle_layout))
                .child(glyph(g, 13.0, soft)),
        );
    }
    Some((left, right))
}

fn toast(message: &str, ok: bool, w: f32, h: f32) -> El {
    let (g, ink) = if ok {
        (&icons::CIRCLE_CHECK, p().dim)
    } else {
        (&icons::CIRCLE_X, p().warn)
    };
    let card_w = (w - 24.0).clamp(0.0, 420.0);
    row()
        .key("git-toast")
        .absolute(w - card_w - 12.0, h - KEYS - 44.0)
        .w(card_w)
        .h(32.0)
        .px(10.0)
        .gap(8.0)
        .radius(8.0)
        .center_y()
        .fill(color(p().bar))
        .border(1.0, color(p().line))
        .role("status")
        .child(glyph(g, 14.0, ink))
        .child(label(message.to_string(), 12.0, p().fg).shrink())
}

/// A card over the middle of the pane.
fn card(key: &'static str, w: f32, h: f32, card_w: f32, card_h: f32) -> El {
    let card_w = card_w.min(w - 16.0).max(0.0);
    rune::col()
        .key(key)
        .absolute(((w - card_w) / 2.0).max(0.0), ((h - card_h) / 2.5).max(0.0))
        .w(card_w)
        .padding(14.0)
        .gap(10.0)
        .radius(10.0)
        .fill(color(p().bg))
        .border(1.0, color(p().line2))
}

fn confirm(question: &str, id: PaneId, w: f32, h: f32) -> El {
    let answer = |yes: bool| {
        move |s: &mut State| {
            with(s, id, |v| {
                if let Some(c) = v.confirm.take()
                    && yes
                {
                    v.confirmed(c.what);
                }
            })
        }
    };
    let merge = question.starts_with("Merge");
    card("git-confirm", w, h, 360.0, 110.0)
        .role("alertdialog")
        .label(question.to_string())
        .child(text(question.to_string()).font(ui(13.0, 500.0)).color(color(p().fg)))
        .child(label(
            if merge {
                "Merges on GitHub with a merge commit."
            } else {
                "This cannot be undone."
            },
            11.5,
            p().faint,
        ))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().grow(1.0))
                .child(
                    button("git-confirm-cancel", "Cancel")
                        .keycap("esc")
                        .build()
                        .on_press(answer(false)),
                )
                .child(
                    button("git-confirm-yes", if merge { "Merge" } else { "Discard" })
                        .primary()
                        .keycap("y")
                        .build()
                        .on_press(answer(true)),
                ),
        )
}

/// Every key of the view.
pub const KEYS_ALL: &[(&str, &str)] = &[
    ("1 2 3", "Changes, History, Pull requests"),
    ("L", "List or stream layout"),
    ("j k ↑ ↓", "Move"),
    ("⇥", "Switch between files and diff"),
    ("↩ l", "Open the diff; in the stream, fold"),
    ("space", "Stage or unstage the file, hunk or line"),
    ("v", "Select a range of lines"),
    ("] [", "Next or previous hunk"),
    ("a", "Stage or unstage everything"),
    ("x d", "Discard, after asking"),
    ("c", "Write the commit message"),
    ("⌘↵", "Commit"),
    ("A", "Amend the last commit"),
    ("P p", "Push, pull"),
    ("s", "Side by side, when wide"),
    ("r", "Refresh, or check again"),
];

fn help(_v: &View, id: PaneId, w: f32, h: f32) -> El {
    let mut c = card("git-help", w, h, 400.0, 400.0)
        .role("dialog")
        .label("Git view keys")
        .on_press(move |s: &mut State| with(s, id, |v| v.help = false))
        .child(text("Keys").font(ui(13.0, 600.0)).color(color(p().fg)));
    for (k, what) in KEYS_ALL {
        c = c.child(
            row()
                .w_full()
                .h(20.0)
                .gap(10.0)
                .center_y()
                .child(row().w(80.0).child(keycap(*k)))
                .child(label(*what, 12.0, p().dim)),
        );
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_subject_hint_counts_against_50_then_72() {
        assert_eq!(subject_hint("fix: a bug\n\nlong body").0, "10/50");
        assert_eq!(subject_hint(&"x".repeat(60)).0, "60/72");
        assert_eq!(subject_hint(&"x".repeat(80)), ("80/72".to_string(), p().warn));
    }

    #[test]
    fn the_column_narrows_in_a_narrow_pane() {
        assert_eq!(column_w(1100.0), COLUMN);
        assert_eq!(column_w(700.0), COLUMN_NARROW);
    }
}
