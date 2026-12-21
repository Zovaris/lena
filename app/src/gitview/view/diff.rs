//! The selected file's diff in the list layout: its header, then unified or side-by-side rows.

use std::ops::Range;

use crate::chrome::tokens::font;
use rune::{El, Tx, WheelEvent, el, row, text};

use crate::State;
use crate::chrome::controls::{Segment, segmented};
use crate::chrome::{icons, mono};
use crate::gitview::git::{File, Section};
use crate::gitview::look::{
    LINE, Offer, counts, diff_line, glyph, gutter, hunk_header, label, side_line, side_text_w, text_w,
};
use crate::gitview::wrap::in_sight;
use crate::gitview::{Focus, Pair, Row, Sight, View};
use crate::panes::PaneId;
use crate::theme::{color, p};

use super::*;

/// The selected file's diff: a header with its path, counts, where it stands and the mode
/// control, then the lines in sight.
pub(super) fn diff(v: &View, id: PaneId, w: f32, h: f32) -> El {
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
        return col.child(
            label(crate::t!("git.diff.no-changes"), font::LABEL, p().faint)
                .px(12.0)
                .pt(12.0),
        );
    };
    let Some((_, d)) = &v.diff else {
        return col.child(diff_head(v, id, file, None, w)).child(
            label(crate::t!("git.loading"), font::LABEL, p().faint)
                .px(12.0)
                .pt(10.0),
        );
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
                .child(label(crate::t!("git.diff.binary"), font::LABEL, p().faint)),
        );
    }
    if d.hunks.is_empty() {
        return col.child(
            label(crate::t!("git.diff.no-text"), font::LABEL, p().faint)
                .px(12.0)
                .pt(12.0),
        );
    }
    let lines_h = h - DIFF_HEAD;
    // Whole lines only.
    let fit = (lines_h / LINE).floor().max(1.0);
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
    let half = ((w - 1.0) / 2.0).floor();
    v.sight.set(Sight {
        text_w: if split { side_text_w(half, gw) } else { text_w(w, gw) },
        h: fit * LINE,
        split,
    });
    let tall = v.diff_rows();
    let top = if v.follow.get() {
        // A little room below the cursor, as an editor keeps.
        let margin = (fit / 4.0).floor().min(3.0) * LINE;
        tall.follow(v.diff_top.get(), v.cursor_row(), fit * LINE, margin)
    } else {
        tall.clamp(v.diff_top.get()).min(tall.last_top(fit * LINE))
    };
    v.diff_top.set(top);
    let drawn = in_sight(&tall, top, fit * LINE);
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
        for (k, sub) in drawn {
            let pair = &v.pairs[k];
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
                sub,
                on && focused,
                target,
                offer(pair.hunk),
            ));
        }
    } else {
        for (i, sub) in drawn {
            let r = v.rows[i];
            lines = lines.child(unified_row(v, id, i, r, w, gw, sub, lit(i), focused, offer(r.hunk)));
        }
    }
    if d.truncated {
        lines = lines.child(
            label(crate::t!("git.diff.truncated"), font::CAPTION, p().faint)
                .px(12.0)
                .pt(4.0),
        );
    }
    col.child(lines)
}

/// Where a file stands, as the diff's header says it.
pub(super) fn standing(f: &File) -> &'static str {
    match f.section {
        Section::Staged => crate::t!("git.section.staged"),
        Section::Unstaged => crate::t!("git.section.not-staged"),
        Section::Untracked => crate::t!("git.section.untracked"),
    }
}

pub(super) fn diff_head(v: &View, id: PaneId, f: &File, hunks: Option<usize>, w: f32) -> El {
    let path = match &f.orig {
        Some(orig) => format!("{orig} → {}", f.path),
        None => f.path.clone(),
    };
    let (dir, name) = match path.rsplit_once('/') {
        Some((d, n)) => (format!("{d}/"), n.to_string()),
        None => (String::new(), path.clone()),
    };
    let what = match hunks {
        Some(n) => crate::tn!("git.diff.hunks", n, standing = standing(f)),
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
        mode(
            "git-mode-unified",
            crate::t!("git.diff.unified"),
            !split_on,
            false,
            false,
        ),
        mode("git-mode-split", crate::t!("git.diff.split"), split_on, !wide, true),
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
        .clip_rounded(0.0)
        .children(back(v, id))
        .child(
            row()
                .shrink()
                // Clipped, so a squeezed name never runs under the counts beside it.
                .clip_rounded(0.0)
                .child(
                    text(dir)
                        .font(mono(font::LABEL, 400.0))
                        .color(color(p().faint))
                        .truncate_head()
                        .shrink(),
                )
                .child(
                    text(name)
                        .font(mono(font::LABEL, 500.0))
                        .color(color(p().fg))
                        .max_lines(1),
                ),
        )
        .children(v.status.lines(f).map(|(a, r)| counts(a, r)))
        .child(label(what, font::CAPTION, p().faint).shrink())
        .child(el().grow(1.0))
        .children(
            (v.split && !wide && !narrow)
                .then(|| label(crate::t!("git.diff.split-note"), font::CAPTION, p().faint).key("git-split-note")),
        )
        .children((!narrow).then(|| segmented("git-mode", modes)))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn unified_row(
    v: &View,
    id: PaneId,
    i: usize,
    r: Row,
    w: f32,
    gw: f32,
    sub: Range<usize>,
    lit: bool,
    focused: bool,
    offer: Offer,
) -> El {
    let Some((_, d)) = &v.diff else { return el() };
    let hunk = &d.hunks[r.hunk];
    let press = move |s: &mut State| with(s, id, |v| v.click_row(i));
    let base = row().key(format!("git-row-{i}")).on_press(press);
    let Some(l) = r.line else {
        return hunk_header(base.w(w).h(LINE), &hunk.header, lit && focused, offer, w);
    };
    diff_line(base, &hunk.lines[l], gw, w, sub, lit, focused)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn pair_row(
    v: &View,
    id: PaneId,
    k: usize,
    pair: &Pair,
    half: f32,
    gw: f32,
    sub: Range<usize>,
    lit: bool,
    target: Option<usize>,
    offer: Offer,
) -> El {
    let Some((_, d)) = &v.diff else { return el() };
    let hunk = &d.hunks[pair.hunk];
    let h = LINE * sub.len() as f32;
    let mut base = row().key(format!("git-pair-{k}")).h(h);
    if let Some(i) = target {
        base = base.on_press(move |s: &mut State| with(s, id, |v| v.click_row(i)));
    }
    if pair.header {
        let header_row = v.row_of(pair.hunk, None);
        let on = header_row == Some(v.cursor) && v.focus == Focus::Diff;
        if let Some(i) = header_row {
            base = base.on_press(move |s: &mut State| with(s, id, |v| v.click_row(i)));
        }
        return hunk_header(base.w(half * 2.0 + 1.0), &hunk.header, on, offer, half * 2.0 + 1.0);
    }
    let side = |line: Option<usize>, old: bool| match line {
        Some(l) => side_line(&hunk.lines[l], old, gw, half, sub.clone(), lit),
        None => el().w(half).h(h).fill(color(p().bar)),
    };
    base.child(side(pair.left, true))
        .child(el().w(1.0).h(h).fill(color(p().line)))
        .child(side(pair.right, false))
}
