//! Drawing the git view: the branch header, the file lists, the diff (unified, or side by side
//! when wide), the footer with the last commit or the commit box, and the toast, confirmation
//! and key overlays. Only the rows in sight are built, so a long diff costs no more per frame
//! than a short one.

use rune::{El, Icon, Tx, WheelEvent, el, icon, row, text};

use super::git::{File, Kind, Line, Section};
use super::{Commit, Focus, Pair, Row, SUBJECT_HARD, SUBJECT_SOFT, View};
use crate::State;
use crate::chrome::{icons, mono, ui};
use crate::panes::{PaneId, Rect};
use crate::pr::{Checks, State as PrState};
use crate::theme::{Rgb, color, p};
use rune::TextEdit;

const HEADER: f32 = 30.0;
const FOOTER: f32 = 28.0;
const COMMIT: f32 = 84.0;
const FILE_ROW: f32 = 22.0;
const DIFF_HEAD: f32 = 26.0;
const LINE: f32 = 18.0;
const CODE: f32 = 11.5;
/// Width of one character of the diff's monospace text.
const CHAR_W: f32 = CODE * 0.6;
/// Characters of a diff line drawn at most; the line is clipped at the pane's edge anyway.
const MAX_CHARS: usize = 400;
/// Narrowest diff that goes side by side.
const SPLIT_MIN: f32 = 720.0;

/// Runs `f` on the git view in pane `id` of the active tab, focusing that pane.
fn with(s: &mut State, id: PaneId, f: impl FnOnce(&mut View)) {
    let tab = &mut s.tabs[s.active];
    tab.layout.focus = id;
    if let Some(v) = tab.pane_mut(id).and_then(|p| p.git.as_deref_mut()) {
        f(v);
    }
}

fn green() -> Rgb {
    p().ansi[2]
}

fn red() -> Rgb {
    p().ansi[1]
}

/// The view of pane `id` at `rect` in the body, dimmed with `dim` while another pane has focus.
pub fn view(v: &View, id: PaneId, rect: Rect, dim: Option<Rgb>) -> El {
    let [x, y, w, h] = rect;
    let foot = v.commit.as_ref().map_or(FOOTER, commit_h);
    let body_h = (h - HEADER - foot).max(0.0);
    let files_w = (w * 0.36).clamp(150.0, 320.0).min(w);
    let diff_w = (w - files_w - 1.0).max(0.0);
    let body = row()
        .key(format!("git-body-{id}"))
        .w(w)
        .h(body_h)
        .child(files(v, id, files_w, body_h))
        .child(el().w(1.0).h(body_h).fill(color(p().line)))
        .child(diff(v, id, diff_w, body_h));
    let mut root = rune::col()
        .key(format!("pane-{id}"))
        .absolute(x, y)
        .size(w, h)
        .clip_rounded(0.0)
        // A press anywhere on the view focuses it, so ⌘W and the other pane shortcuts reach it.
        .on_press(move |s: &mut State| s.tabs[s.active].layout.focus = id)
        .child(header(v, w))
        .child(body)
        .child(footer(v, id, w));
    root = root.children(v.toast.as_ref().map(|t| toast(&t.text, t.ok, w, h, foot)));
    root = root.children(v.confirm.as_ref().map(|c| confirm(&c.question, id, w, h)));
    root = root.children(v.help.then(|| help(id, w, h)));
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

fn label(s: impl Into<String>, size: f32, ink: Rgb) -> El {
    text(s.into()).font(ui(size, 400.0)).color(color(ink)).max_lines(1)
}

fn code(s: impl Into<String>, ink: Rgb) -> El {
    text(s.into()).font(mono(CODE, 400.0)).color(color(ink)).max_lines(1)
}

fn glyph(g: &'static Icon, size: f32, ink: Rgb) -> El {
    icon(g, size).color(color(ink)).icon_stroke_scale(0.875)
}

/// The branch, how far it is from its upstream, the worktree, the pull request and its checks,
/// and a push or pull while one runs.
fn header(v: &View, w: f32) -> El {
    let st = &v.status;
    let branch = st.branch.clone().unwrap_or_else(|| format!("detached at {}", st.oid));
    let mut r = row()
        .key("git-header")
        .w(w)
        .h(HEADER)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .fill(color(p().bar))
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .child(glyph(&icons::GIT_BRANCH, 13.0, p().dim))
        .child(
            text(branch)
                .font(mono(12.0, 600.0))
                .color(color(p().fg))
                .max_lines(1)
                .shrink(),
        );
    if st.ahead > 0 {
        r = r
            .child(glyph(&icons::ARROW_UP, 11.0, p().dim))
            .child(code(st.ahead.to_string(), p().dim));
    }
    if st.behind > 0 {
        r = r
            .child(glyph(&icons::ARROW_DOWN, 11.0, p().warn))
            .child(code(st.behind.to_string(), p().warn));
    }
    if st.upstream.is_none() && st.branch.is_some() && v.loaded {
        r = r.child(label("no upstream", 11.0, p().faint));
    }
    if let Some(wt) = &v.worktree {
        r = r
            .child(glyph(&icons::FOLDER_GIT, 12.0, p().faint))
            .child(code(wt.clone(), p().faint));
    }
    if let Some(pr) = v.pr {
        let open = pr.state == PrState::Open;
        let ink = if open { p().dim } else { p().faint };
        let mark = match pr.checks {
            _ if !open => None,
            Checks::None => None,
            Checks::Passing => Some((&icons::CIRCLE_CHECK, p().dim)),
            Checks::Pending => Some((&icons::CIRCLE_DASHED, p().faint)),
            Checks::Failing => Some((&icons::CIRCLE_X, p().warn)),
        };
        r = r.child(el().w(4.0)).child(
            row()
                .key("git-pr")
                .gap(4.0)
                .center_y()
                .help(pr.summary())
                .label(pr.summary())
                .child(glyph(&icons::GIT_PULL_REQUEST, 12.0, ink))
                .child(code(format!("#{}", pr.number), ink))
                .children(mark.map(|(g, ink)| glyph(g, 12.0, ink))),
        );
    }
    r = r.child(el().grow(1.0));
    if let Some(busy) = v.busy {
        r = r
            .child(
                icon(&icons::LOADER_CIRCLE, 11.0)
                    .key("git-busy")
                    .color(color(p().faint))
                    .looping(rune::LoopSpec::rotation(1.0)),
            )
            .child(label(format!("{busy}…"), 11.5, p().dim));
    }
    r
}

/// One line of the file lists as drawn: a list's title, or a file.
enum Entry {
    Title(Section, usize),
    File(usize),
}

fn entries(v: &View) -> Vec<Entry> {
    let mut out = Vec::new();
    for section in Section::ALL {
        let n = v.status.count(section);
        if n == 0 {
            continue;
        }
        out.push(Entry::Title(section, n));
        out.extend(
            v.status
                .files
                .iter()
                .enumerate()
                .filter(|(_, f)| f.section == section)
                .map(|(i, _)| Entry::File(i)),
        );
    }
    out
}

/// Where `want` is in sight in a list of `fit` rows starting at `top`: the new top.
fn keep_in_sight(top: usize, want: usize, fit: usize) -> usize {
    if want < top {
        want
    } else if want >= top + fit {
        want + 1 - fit
    } else {
        top
    }
}

fn file_icon(f: &File) -> (&'static Icon, Rgb) {
    match f.letter {
        'A' => (&icons::FILE_PLUS, green()),
        '?' => (&icons::FILE_QUESTION, p().dim),
        'D' => (&icons::FILE_MINUS, red()),
        'U' => (&icons::FILE_X, p().warn),
        _ => (&icons::FILE_DIFF, p().dim),
    }
}

fn files(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let list = entries(v);
    let fit = ((h - 8.0) / FILE_ROW).floor().max(1.0) as usize;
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
        .py(4.0)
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
    if v.loaded && list.is_empty() {
        col = col.child(
            rune::col()
                .key("git-clean")
                .w(w)
                .pt(24.0)
                .gap(6.0)
                .items_center()
                .child(glyph(&icons::CIRCLE_CHECK, 18.0, p().faint))
                .child(label("Working tree clean", 12.0, p().faint)),
        );
    } else if !v.loaded {
        col = col.child(label("Reading the repository…", 12.0, p().faint).px(12.0).pt(12.0));
    }
    for entry in list.iter().skip(top).take(fit) {
        col = col.child(match *entry {
            Entry::Title(section, n) => row()
                .key(format!("git-title-{}", section.title().to_lowercase()))
                .w(w)
                .h(FILE_ROW)
                .px(10.0)
                .gap(6.0)
                .center_y()
                .child(text(section.title()).font(ui(11.0, 600.0)).color(color(p().faint)))
                .child(code(n.to_string(), p().faint)),
            Entry::File(i) => file_row(v, id, i, w, focused),
        });
    }
    col
}

fn file_row(v: &View, id: PaneId, i: usize, w: f32, focused: bool) -> El {
    let f = &v.status.files[i];
    let selected = i == v.sel;
    let (g, ink) = file_icon(f);
    let (dir, name) = match f.path.rsplit_once('/') {
        Some((d, n)) => (Some(d), n),
        None => (None, f.path.as_str()),
    };
    let letter_ink = match f.letter {
        'A' => green(),
        'D' => red(),
        'U' => p().warn,
        _ => p().dim,
    };
    let mut r = row()
        .key(format!("git-file-{i}"))
        .w(w)
        .h(FILE_ROW)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .hover(color(p().hover))
        .label(format!("{} {}", f.letter, f.path))
        .on_press(move |s: &mut State| with(s, id, |v| v.click_file(i)))
        .child(glyph(g, 13.0, ink))
        .child(
            text(name.to_string())
                .font(ui(12.0, 400.0))
                .color(color(p().fg))
                .max_lines(1)
                .shrink(),
        )
        .children(dir.map(|d| {
            text(d.to_string())
                .font(ui(11.0, 400.0))
                .color(color(p().faint))
                .truncate_head()
                .shrink()
                .grow(1.0)
        }));
    if dir.is_none() {
        r = r.child(el().grow(1.0));
    }
    r = r.child(code(f.letter.to_string(), letter_ink).w(10.0));
    if selected {
        let fill = if focused { p().selection } else { p().hover };
        r = r.fill(color(fill));
    }
    r
}

/// Line numbers' width for numbers up to `max`.
fn gutter(max: u32) -> f32 {
    let digits = max.max(1).ilog10() + 1;
    digits.max(3) as f32 * CHAR_W + 10.0
}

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
            .child(diff_head(file, None, false, w))
            .child(label("Loading…", 12.0, p().faint).px(12.0).pt(10.0));
    };
    let split = v.split && w >= SPLIT_MIN;
    col = col.child(diff_head(file, Some((d.added(), d.removed())), split, w));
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
    let mut lines = rune::col().key("git-lines").w(w).h(lines_h).clip_rounded(0.0);
    if split {
        let half = ((w - 1.0) / 2.0).floor();
        for (k, pair) in v.pairs.iter().enumerate().skip(top).take(fit) {
            let row_of = |line: Option<usize>| line.and_then(|l| v.row_of(pair.hunk, Some(l)));
            let on = !pair.header && [pair.left, pair.right].into_iter().any(|l| row_of(l).is_some_and(lit));
            let target = row_of(pair.right.or(pair.left));
            lines = lines.child(pair_row(v, id, k, pair, half, gw, on && focused, target));
        }
    } else {
        for (i, r) in v.rows.iter().enumerate().skip(top).take(fit) {
            lines = lines.child(unified_row(v, id, i, *r, w, gw, lit(i), focused));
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

fn diff_head(f: &File, counts: Option<(usize, usize)>, split: bool, w: f32) -> El {
    let what = match f.section {
        Section::Staged => "staged",
        Section::Unstaged => "unstaged",
        Section::Untracked => "untracked",
    };
    let path = match &f.orig {
        Some(orig) => format!("{orig} → {}", f.path),
        None => f.path.clone(),
    };
    row()
        .key("git-diff-head")
        .w(w)
        .h(DIFF_HEAD)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .child(
            text(path)
                .font(mono(11.5, 500.0))
                .color(color(p().fg))
                .truncate_head()
                .shrink(),
        )
        .children(counts.map(|(a, r)| {
            row()
                .gap(6.0)
                .child(code(format!("+{a}"), green()))
                .child(code(format!("−{r}"), red()))
        }))
        .child(el().grow(1.0))
        .child(label(
            if split {
                format!("{what} · side by side")
            } else {
                what.to_string()
            },
            11.0,
            p().faint,
        ))
}

/// Text as drawn: tabs as four spaces, cut at [`MAX_CHARS`].
fn shown(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if out.len() >= MAX_CHARS {
            out.push('…');
            break;
        }
        if c == '\t' {
            out.push_str("    ");
        } else {
            out.push(c);
        }
    }
    out
}

/// A line's text, its changed words on a stronger tint.
fn content(line: &Line, ink: Rgb, mark: Option<Rgb>) -> El {
    let mut r = row().h(LINE).center_y();
    match (line.changed, mark) {
        (Some((a, b)), Some(mark)) if b <= line.text.len() => {
            let t = &line.text;
            if a > 0 {
                r = r.child(code(shown(&t[..a]), ink));
            }
            r = r.child(code(shown(&t[a..b]), ink).fill(color(mark).alpha(0.32)).radius(2.0));
            if b < t.len() {
                r = r.child(code(shown(&t[b..]), ink));
            }
        }
        _ => r = r.child(code(shown(&line.text), ink)),
    }
    r
}

fn number(n: Option<u32>, w: f32) -> El {
    row()
        .w(w)
        .h(LINE)
        .pr(6.0)
        .center_y()
        .child(el().grow(1.0))
        .children(n.map(|n| code(n.to_string(), p().faint)))
}

/// Tint, sign and ink of a line.
fn look(kind: Kind) -> (Option<Rgb>, &'static str, Rgb) {
    match kind {
        Kind::Added => (Some(green()), "+", p().fg),
        Kind::Removed => (Some(red()), "-", p().fg),
        _ => (None, " ", p().dim),
    }
}

#[allow(clippy::too_many_arguments)]
fn unified_row(v: &View, id: PaneId, i: usize, r: Row, w: f32, gw: f32, lit: bool, focused: bool) -> El {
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
        return hunk_header(base, &hunk.header, lit, focused);
    };
    let line = &hunk.lines[l];
    let (tint, sign, ink) = look(line.kind);
    let mut out = base
        .child(number(line.old, gw))
        .child(number(line.new, gw))
        .child(code(sign, tint.unwrap_or(p().faint)).w(CHAR_W * 2.0))
        .child(content(line, ink, tint));
    out = paint(out, tint, lit, focused);
    out
}

#[allow(clippy::too_many_arguments)]
fn pair_row(v: &View, id: PaneId, k: usize, pair: &Pair, half: f32, gw: f32, lit: bool, target: Option<usize>) -> El {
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
        return hunk_header(base.w(half * 2.0 + 1.0), &hunk.header, on, true);
    }
    let side = |line: Option<usize>, old: bool| {
        let mut cell = row().w(half).h(LINE).center_y().clip_rounded(0.0);
        if let Some(l) = line {
            let line = &hunk.lines[l];
            let (tint, _, ink) = look(line.kind);
            cell = cell
                .child(number(if old { line.old } else { line.new }, gw))
                .child(content(line, ink, tint));
            if let Some(t) = tint {
                cell = cell.fill(color(t).alpha(0.10));
            }
        } else {
            cell = cell.fill(color(p().bar));
        }
        cell
    };
    let mut out = base
        .child(side(pair.left, true))
        .child(el().w(1.0).h(LINE).fill(color(p().line)))
        .child(side(pair.right, false));
    if lit {
        out = out.border(1.0, color(p().accent).alpha(0.6));
    }
    out
}

fn hunk_header(base: El, header: &str, lit: bool, focused: bool) -> El {
    let fill = if lit && focused { p().selection } else { p().bar };
    base.fill(color(fill)).px(10.0).child(code(shown(header), p().faint))
}

/// The line's tint, and the cursor or range over it.
fn paint(el: El, tint: Option<Rgb>, lit: bool, focused: bool) -> El {
    match (lit, focused) {
        (true, true) => el.fill(color(p().selection)),
        (true, false) => el.fill(color(p().hover)),
        _ => match tint {
            Some(t) => el.fill(color(t).alpha(0.10)),
            None => el,
        },
    }
}

/// The last commit and the main keys, or the commit box while it is open.
fn footer(v: &View, id: PaneId, w: f32) -> El {
    if let Some(c) = &v.commit {
        return commit_box(c, v.status.count(Section::Staged), id, w);
    }
    let last = if v.last.is_empty() {
        "No commits yet".to_string()
    } else {
        v.last.clone()
    };
    row()
        .key("git-footer")
        .w(w)
        .h(FOOTER)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
        .child(glyph(&icons::GIT_COMMIT, 13.0, p().faint))
        .child(label(last, 11.5, p().dim).shrink())
        .child(el().grow(1.0))
        .child(hints(&[
            ("space", "stage"),
            ("c", "commit"),
            ("P", "push"),
            ("?", "keys"),
        ]))
}

fn hints(keys: &[(&str, &str)]) -> El {
    let mut r = row().gap(10.0).center_y();
    for (k, what) in keys {
        r = r.child(
            row()
                .gap(4.0)
                .center_y()
                .child(keycap(k))
                .child(label(*what, 11.0, p().faint)),
        );
    }
    r
}

fn keycap(k: &str) -> El {
    el().px(4.0)
        .radius(4.0)
        .border(1.0, color(p().line))
        .child(text(k.to_string()).font(mono(10.0, 400.0)).color(color(p().faint)))
}

/// The commit box's height: room for one line of message, and more as it grows.
fn commit_h(c: &Commit) -> f32 {
    let lines = c.message().split('\n').count().clamp(1, MESSAGE_LINES);
    COMMIT + 17.0 * (lines - 1) as f32
}

/// Lines of the message the box shows at once, the caret's among them.
const MESSAGE_LINES: usize = 3;
/// Width of one character of the message's text, about: enough to keep the caret in sight.
const MESSAGE_CHAR_W: f32 = 6.6;

/// The lines of `edit` in sight, each as its text with the selection marked and the caret
/// drawn where it is. A line too long for `w` keeps its end before the caret in sight.
fn message_lines(edit: &TextEdit, w: f32) -> El {
    let text = edit.text.as_str();
    let (a, b) = edit.range();
    let caret = edit.focus.min(text.len());
    let mut starts = vec![0];
    starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    let caret_line = starts.iter().rposition(|&s| s <= caret).unwrap_or(0);
    let first = caret_line
        .saturating_sub(MESSAGE_LINES - 1)
        .min(starts.len().saturating_sub(MESSAGE_LINES));
    let fit = ((w / MESSAGE_CHAR_W) as usize).max(8);
    let piece = |s: &str, ink: Rgb| text_el(s, ink);
    let mut col = rune::col().w_full().gap(1.0);
    for (n, &start) in starts.iter().enumerate().skip(first).take(MESSAGE_LINES) {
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
        let mut line = row()
            .key(format!("git-commit-line-{n}"))
            .w_full()
            .h(16.0)
            .center_y()
            .clip_rounded(0.0);
        if from > start {
            line = line.child(piece("…", p().faint));
        }
        let cursor = || el().key("git-commit-caret").size(1.0, 15.0).fill(color(p().fg));
        let sel_from = sa.max(from);
        line = line.child(piece(&text[from..sel_from.max(from)], p().fg));
        if n == caret_line && caret == sel_from {
            line = line.child(cursor());
        }
        if sb > sel_from {
            line = line.child(
                el().fill(color(p().selection))
                    .child(piece(&text[sel_from..sb], p().fg)),
            );
        }
        if n == caret_line && caret == sb && sb != sel_from {
            line = line.child(cursor());
        }
        line = line.child(piece(&text[sb.max(from)..end], p().fg));
        col = col.child(line);
    }
    col
}

fn text_el(s: &str, ink: Rgb) -> El {
    text(s.to_string()).font(ui(12.5, 400.0)).color(color(ink)).max_lines(1)
}

/// How long the first line is against the length it should keep to: faint within 50
/// characters, then against 72, and in the warning color past it.
fn subject_hint(message: &str) -> (String, Rgb) {
    let n = message.lines().next().unwrap_or("").chars().count();
    let limit = if n <= SUBJECT_SOFT { SUBJECT_SOFT } else { SUBJECT_HARD };
    let ink = if n > SUBJECT_HARD { p().warn } else { p().faint };
    (format!("{n}/{limit}"), ink)
}

fn commit_box(c: &Commit, staged: usize, id: PaneId, w: f32) -> El {
    let amend = c.amend;
    let body = if c.message().is_empty() {
        row()
            .child(el().key("git-commit-caret").size(1.0, 15.0).fill(color(p().fg)))
            .child(
                text(if amend {
                    "Keep the last message"
                } else {
                    "Commit message"
                })
                .font(ui(12.5, 400.0))
                .color(color(p().faint)),
            )
    } else {
        message_lines(&c.edit, w - 40.0)
    };
    let field = row()
        .key("git-commit-field")
        .w_full()
        .min_h(30.0)
        .px(8.0)
        .py(6.0)
        .radius(6.0)
        .border(1.0, color(p().accent).alpha(0.7))
        .role("textbox")
        .label("Commit message")
        .child(body.shrink().grow(1.0));
    let check = if amend { &icons::SQUARE_CHECK } else { &icons::SQUARE };
    let amend_toggle = row()
        .key("git-amend")
        .gap(5.0)
        .px(4.0)
        .h(20.0)
        .radius(4.0)
        .center_y()
        .hover(color(p().hover))
        .role("checkbox")
        .label("Amend the last commit")
        .on_press(move |s: &mut State| with(s, id, View::toggle_amend))
        .child(glyph(check, 13.0, if amend { p().accent } else { p().faint }))
        .child(label("Amend", 11.5, p().dim));
    let what = if amend {
        "amends the last commit".to_string()
    } else {
        match staged {
            0 => "nothing staged".to_string(),
            1 => "1 file staged".to_string(),
            n => format!("{n} files staged"),
        }
    };
    rune::col()
        .key("git-commit")
        .w(w)
        .h(commit_h(c))
        .px(10.0)
        .py(8.0)
        .gap(6.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
        .fill(color(p().bar))
        .child(field)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(amend_toggle)
                .child(label(what, 11.0, p().faint))
                .children((!c.message().is_empty()).then(|| {
                    let (hint, ink) = subject_hint(c.message());
                    code(hint, ink)
                        .key("git-commit-length")
                        .help("First line length: aim for 50, at most 72")
                }))
                .child(el().grow(1.0))
                .child(hints(&[("↩", "commit"), ("⇥", "amend"), ("esc", "cancel")])),
        )
}

fn toast(message: &str, ok: bool, w: f32, h: f32, foot: f32) -> El {
    let (g, ink) = if ok {
        (&icons::CIRCLE_CHECK, p().dim)
    } else {
        (&icons::CIRCLE_X, p().warn)
    };
    let card_w = (w - 24.0).clamp(0.0, 420.0);
    row()
        .key("git-toast")
        .absolute(w - card_w - 12.0, h - foot - 44.0)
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
        .border(1.0, color(p().line))
}

fn confirm(question: &str, id: PaneId, w: f32, h: f32) -> El {
    let button = |key: &'static str, title: &'static str, yes: bool| {
        row()
            .key(key)
            .h(26.0)
            .px(10.0)
            .radius(6.0)
            .center_y()
            .border(1.0, color(if yes { p().warn } else { p().line }))
            .hover(color(p().hover))
            .on_press(move |s: &mut State| {
                with(s, id, |v| {
                    if let Some(c) = v.confirm.take()
                        && yes
                    {
                        v.act(c.op);
                    }
                })
            })
            .child(label(title, 12.0, if yes { p().warn } else { p().dim }))
    };
    card("git-confirm", w, h, 360.0, 110.0)
        .role("alertdialog")
        .label(question.to_string())
        .child(text(question.to_string()).font(ui(13.0, 500.0)).color(color(p().fg)))
        .child(label("This cannot be undone.", 11.5, p().faint))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(hints(&[("y", "discard")]))
                .child(el().grow(1.0))
                .child(button("git-confirm-cancel", "Cancel", false))
                .child(button("git-confirm-yes", "Discard", true)),
        )
}

/// Every key of the view.
pub const KEYS: &[(&str, &str)] = &[
    ("j k ↑ ↓", "Move"),
    ("⇥", "Switch between files and diff"),
    ("↩ l", "Open the diff"),
    ("space", "Stage or unstage the file, or the line"),
    ("v", "Select a range of lines"),
    ("↩ (diff)", "Stage or unstage the hunk"),
    ("] [", "Next or previous hunk"),
    ("a", "Stage or unstage everything"),
    ("d", "Discard, after asking"),
    ("c", "Commit"),
    ("A", "Amend the last commit"),
    ("P", "Push"),
    ("p", "Pull"),
    ("s", "Side by side, when wide"),
    ("r", "Refresh"),
    ("⌃d ⌃u", "Half a page down or up"),
];

fn help(id: PaneId, w: f32, h: f32) -> El {
    let mut c = card("git-help", w, h, 380.0, 360.0)
        .role("dialog")
        .label("Git view keys")
        .on_press(move |s: &mut State| with(s, id, |v| v.help = false))
        .child(text("Keys").font(ui(13.0, 600.0)).color(color(p().fg)));
    for (k, what) in KEYS {
        c = c.child(
            row()
                .w_full()
                .h(18.0)
                .gap(10.0)
                .center_y()
                .child(row().w(80.0).child(keycap(k)))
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
    fn the_list_keeps_the_selection_in_sight() {
        assert_eq!(keep_in_sight(0, 3, 10), 0);
        assert_eq!(keep_in_sight(0, 12, 10), 3);
        assert_eq!(keep_in_sight(5, 2, 10), 2);
    }

    #[test]
    fn tabs_expand_and_long_lines_are_cut() {
        assert_eq!(shown("\tx"), "    x");
        let long = "x".repeat(10_000);
        assert!(shown(&long).chars().count() <= MAX_CHARS + 1);
    }

    #[test]
    fn line_numbers_get_room_for_their_digits() {
        assert!(gutter(99_999) > gutter(10));
        assert_eq!(gutter(1), gutter(999));
    }
}
