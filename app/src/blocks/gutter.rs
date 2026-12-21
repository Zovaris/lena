//! The command blocks' marks in a pane's left padding: a short tick beside each prompt row (not a
//! line down the whole block), red when the command failed, and how long a slow command took at its end. Hovering a
//! mark lights its block; a click picks it for the block actions. Only the blocks on screen are
//! drawn, so the cost does not grow with the scrollback.

use crate::chrome::tokens::radius;
use rune::{Cursor, El, Family, TextStyle};

use crate::actions::Action;
use crate::blocks::{self, Shown};
use crate::panes::{PAD_X, PAD_Y, Pane};
use crate::theme::{cell_h, cell_w, color, glyph_size, p};
use crate::vt::{BlockText, Scroll};
use crate::{Outcome, State};

/// The marks for `pane`'s blocks, placed in the pane's own points.
pub fn view(pane: &Pane) -> Vec<El> {
    let rows = pane.rows.len() as i64;
    let mut out = Vec::new();
    for b in &pane.blocks {
        let (top, bottom) = (b.top.max(0), b.bottom.min(rows));
        if top >= bottom {
            continue;
        }
        let lit = pane.block == Some(b.id) || pane.block_hover == Some(b.id);
        let y = PAD_Y + top as f32 * cell_h();
        let h = (bottom - top) as f32 * cell_h();
        if lit {
            out.push(
                rune::el()
                    .key(format!("block-lit-{}-{}", pane.id, b.id))
                    .absolute(PAD_X, y)
                    .size(f32::from(pane.cols) * cell_w(), h)
                    .fill(color(p().selection).alpha(0.35))
                    .inert(),
            );
        }
        if let Some((mark_y, mark_h)) = mark_rect(b) {
            out.push(
                rune::el()
                    .key(format!("block-mark-{}-{}", pane.id, b.id))
                    .absolute(MARK_X, mark_y)
                    .size(2.0, mark_h)
                    .radius(radius::pill(2.0))
                    .fill(mark_color(b, lit))
                    .inert(),
            );
        }
        let (pane_id, id) = (pane.id, b.id);
        out.push(
            rune::el()
                .key(format!("block-hit-{}-{}", pane.id, b.id))
                .absolute(0.0, y)
                .size(PAD_X, h)
                .cursor(Cursor::Pointer)
                .on_hover_change(move |s: &mut State, inside, _: &mut rune::Tx| {
                    if let Some(pane) = s.tabs[s.active].pane_mut(pane_id) {
                        if inside {
                            pane.block_hover = Some(id);
                        } else if pane.block_hover == Some(id) {
                            pane.block_hover = None;
                        }
                    }
                })
                .on_press(move |s: &mut State| {
                    let tab = &mut s.tabs[s.active];
                    tab.layout.focus = pane_id;
                    if let Some(pane) = tab.pane_mut(pane_id) {
                        pane.block = if pane.block == Some(id) { None } else { Some(id) };
                    }
                }),
        );
        if let Some(label) = took_label(pane, b) {
            out.push(label);
        }
    }
    out
}

/// Where a block's tick sits: in the middle of the pane's left padding, clear of the window's
/// edge and of the first column.
const MARK_X: f32 = (PAD_X - 2.0) / 2.0;

/// The tick at a block's prompt row, in pane points; `None` when the prompt row is off screen.
fn mark_rect(b: &Shown) -> Option<(f32, f32)> {
    (b.top >= 0).then(|| (PAD_Y + b.top as f32 * cell_h() + cell_h() * 0.25, cell_h() * 0.5))
}

fn mark_color(b: &Shown, lit: bool) -> rune::Color {
    let failed = b.exit.is_some_and(|c| c != 0);
    match (failed, lit) {
        (true, true) => color(p().ansi[1]),
        (true, false) => color(p().ansi[1]).alpha(0.6),
        (false, true) => color(p().dim),
        (false, false) => color(p().faint),
    }
}

/// How long a slow command took, dimmed at the right end of its last row, or of its prompt
/// row when output fills the last one.
fn took_label(pane: &Pane, b: &Shown) -> Option<El> {
    let text = blocks::took(b.took?);
    let width = text.chars().count() + 1;
    let cols = usize::from(pane.cols);
    let room = |row: i64| {
        let line = pane.lines.get(usize::try_from(row).ok()?)?;
        let used = line.iter().rposition(|c| !c.is_whitespace()).map_or(0, |i| i + 1);
        (used + width < cols).then_some(row)
    };
    let row = room(b.bottom - 1).or_else(|| room(b.top))?;
    let x = PAD_X + (cols - width) as f32 * cell_w();
    Some(
        rune::text(text)
            .key(format!("block-took-{}-{}", pane.id, b.id))
            .font(
                TextStyle::new(glyph_size(), 400.0)
                    .family(Family::Named(crate::theme::families()))
                    .lh(cell_h()),
            )
            .color(color(p().dim))
            .max_lines(1)
            .absolute(x, PAD_Y + row as f32 * cell_h())
            .inert(),
    )
}

/// Runs a block action on `pane`: on its picked block, or the last command when none is picked.
pub fn act(pane: &mut Pane, action: Action) -> Outcome {
    let Some(term) = &pane.term else {
        return Outcome::Unhandled;
    };
    let text = |what| match term.block_text(what, pane.block) {
        Some(text) if !text.is_empty() => Outcome::Copy(text),
        _ => Outcome::Unhandled,
    };
    match action {
        Action::CopyOutput => text(BlockText::Output),
        Action::CopyCommand => text(BlockText::Command),
        Action::Rerun => {
            term.rerun(pane.block);
            pane.block = None;
            pane.selection = None;
            Outcome::Done
        }
        Action::PrevFailed | Action::NextFailed if term.scrollable() => {
            term.scroll(Scroll::Failed(if action == Action::PrevFailed { -1 } else { 1 }));
            Outcome::Done
        }
        _ => Outcome::Unhandled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(top: i64, bottom: i64) -> Shown {
        Shown {
            id: 1,
            top,
            bottom,
            exit: Some(1),
            running: false,
            took: None,
        }
    }

    #[test]
    fn the_mark_is_a_short_tick_at_the_prompt_row_not_a_bar_down_the_block() {
        let (y, h) = mark_rect(&shown(3, 40)).unwrap();
        assert!(y >= PAD_Y + 3.0 * cell_h() && y + h <= PAD_Y + 4.0 * cell_h());
        assert!(h < cell_h());
        assert_eq!(mark_rect(&shown(-2, 10)), None);
    }
}
