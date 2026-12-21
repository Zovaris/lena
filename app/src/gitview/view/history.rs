//! History: the recent commits beside the selected one's files.

use crate::chrome::tokens::font;
use rune::{El, row, text};

use crate::State;
use crate::chrome::controls::RADIUS;
use crate::chrome::ui;
use crate::gitview::View;
use crate::gitview::look::{label, small_code};
use crate::panes::PaneId;
use crate::theme::{color, p};

use super::*;

/// History's column: the switch and the recent commits.
pub(super) fn history_column(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let top = column_top(v, id, w);
    let mut col = rune::col()
        .key("git-history")
        .w(w)
        .h(h)
        .px(4.0)
        .clip_rounded(0.0)
        .children(top);
    if v.log.is_empty() {
        return col.child(
            label(crate::t!("git.no-commits"), font::LABEL, p().faint)
                .px(8.0)
                .pt(8.0),
        );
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
pub fn commit_row(c: &crate::gitview::git::Commit, i: usize, on: bool, now: i64, w: f32) -> El {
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
                .font(ui(font::LABEL, 400.0))
                .color(color(p().fg))
                .max_lines(1)
                .shrink()
                .grow(1.0),
        )
        .child(label(crate::gitview::gh::age(now - c.time), font::CAPTION, p().faint));
    if on {
        r = r.fill(color(p().raised));
    }
    r
}
