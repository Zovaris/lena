//! Drawing the stream: the file headers over their hunks, and a commit's files read only.

use crate::chrome::tokens::font;
use std::collections::HashSet;

use rune::{El, Tx, WheelEvent, el, row};

use crate::State;
use crate::chrome::icons;
use crate::chrome::mono;
use crate::gitview::git::{Changed, File, Section};
use crate::gitview::look::{
    CHAR_W, LINE, Offer, code, counts, diff_line, glyph, gutter, hunk_header, label, letter_ink, shown_letter,
};
use crate::gitview::view::with;
use crate::gitview::{Focus, Layout, View, key_of};
use crate::panes::PaneId;
use crate::theme::{color, p};

use super::*;

/// The first row drawn so that `cursor` is in sight in `h` points, from the last `top`.
pub(super) fn top_for(rows: &[SRow], top: usize, cursor: usize, h: f32) -> usize {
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
pub(super) fn standing(v: &View, f: &File) -> String {
    let both = v.status.files.iter().filter(|g| g.path == f.path).count() > 1;
    match f.section {
        Section::Staged if f.letter == 'A' => crate::t!("git.section.staged-new").into(),
        Section::Staged if both => crate::t!("git.section.staged-more").into(),
        Section::Staged => crate::t!("git.section.staged").into(),
        Section::Unstaged if both => crate::t!("git.section.partly-staged").into(),
        Section::Unstaged => crate::t!("git.section.not-staged").into(),
        Section::Untracked => crate::t!("git.section.untracked").into(),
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
            (_, true) => &crate::gitview::glyphs::SQUARE_MINUS,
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
                .clip_rounded(0.0)
                .child(
                    rune::text(dir)
                        .font(mono(font::LABEL, 400.0))
                        .color(color(pal.faint))
                        .truncate_head()
                        .shrink(),
                )
                .child(
                    rune::text(name)
                        .font(mono(font::LABEL, 500.0))
                        .color(color(pal.fg))
                        .max_lines(1),
                ),
        )
        .children(lines.map(|(a, r)| counts(a, r)))
        .child(el().grow(1.0))
        .children(note.map(|n| label(n, font::CAPTION, pal.faint).shrink_by(4.0)))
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
                        .label(crate::t!("git.stream.stage-file", path = f.path))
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
                    None => crate::t!("git.loading"),
                    Some(d) if d.binary => crate::t!("git.diff.binary"),
                    Some(_) => crate::t!("git.diff.no-text"),
                };
                row()
                    .key(format!("git-stream-note-{k}"))
                    .w(w)
                    .h(LINE)
                    .px(40.0)
                    .center_y()
                    .on_press(press)
                    .child(label(what, font::CAPTION, p().faint))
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
                    w,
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
                f.diff.binary.then(|| crate::t!("git.diff.binary").to_string()),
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
                    w,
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
