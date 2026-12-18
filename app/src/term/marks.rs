//! OSC 133 prompt marks: the command blocks they make, and the absolute lines that keep the
//! blocks in place as the scrollback is trimmed.

use std::time::Instant;

use ghostty_vt::terminal::{Point, PointCoordinate, PointSpace};

use super::screen::{Screen, text};
use super::types::{BlockText, Viewport};
use crate::activity::{OscScanner, Signal};
use crate::blocks::{Mark as BlockMark, Shown};

impl Screen {
    /// Writes PTY output to the terminal, stopping at each OSC 133 mark to note it where the
    /// cursor stands.
    pub(super) fn write(&mut self, bytes: &[u8], osc: &mut OscScanner, signals: &mut Vec<Signal>) {
        let mut rest = bytes;
        while !rest.is_empty() {
            let (n, mark) = osc.feed_until_mark(rest, signals);
            self.term.vt_write(&rest[..n]);
            rest = &rest[n..];
            if let Some(mark) = mark {
                self.on_mark(mark);
            }
        }
    }

    /// Notes an OSC 133 mark at the cursor, on the primary screen.
    pub(super) fn on_mark(&mut self, mark: BlockMark) {
        if !self.primary() {
            return;
        }
        if mark == BlockMark::Input && !std::mem::replace(&mut self.prompted, true) {
            self.drop_leading_blank_rows();
        }
        self.sync_lines();
        let Some(at) = self.cursor_line() else { return };
        let cols = self.term.cols().unwrap_or(1);
        let (term, first) = (&self.term, self.first);
        self.blocks.mark(mark, at, Instant::now(), |from, to| {
            text(term, first, from, (to - 1, cols.saturating_sub(1))).unwrap_or_default()
        });
        if mark == BlockMark::Input {
            let last = cols.saturating_sub(1);
            self.blocks.skip_blank_prompt_lines(|line| {
                text(term, first, (line, 0), (line, last)).is_some_and(|t| t.trim().is_empty())
            });
        }
    }

    /// Removes the blank rows above the first prompt of a fresh screen, which a prompt that
    /// begins with a newline (starship's `add_newline`, printed from inside `$(...)` where the
    /// shell integration cannot strip it) leaves at the top: the first line then sits at the
    /// pane's padding, as it does on the left. Only while nothing has scrolled and every row
    /// above the cursor is blank; the rows are deleted and the cursor follows them up.
    pub(super) fn drop_leading_blank_rows(&mut self) {
        let (Ok(total), Ok(rows), Ok(cols), Ok(y)) = (
            self.term.total_rows(),
            self.term.rows(),
            self.term.cols(),
            self.term.cursor_y(),
        ) else {
            return;
        };
        if y == 0 || total > usize::from(rows) || self.first != 0 {
            return;
        }
        let last = cols.saturating_sub(1);
        let blank = (0..u64::from(y))
            .all(|line| text(&self.term, 0, (line, 0), (line, last)).is_some_and(|t| t.trim().is_empty()));
        if blank {
            self.term
                .vt_write(format!("\x1b7\x1b[1;1H\x1b[{y}M\x1b8\x1b[{y}A").as_bytes());
        }
    }

    /// The cursor's absolute line and column.
    pub(super) fn cursor_line(&self) -> Option<(u64, u16)> {
        let total = self.term.total_rows().ok()? as u64;
        let rows = u64::from(self.term.rows().ok()?);
        let (x, y) = (self.term.cursor_x().ok()?, u64::from(self.term.cursor_y().ok()?));
        Some((self.first + total.saturating_sub(rows) + y, x))
    }

    /// Brings [`Self::first`] up to date with the rows trimmed off the top of the scrollback
    /// since the last call, drops the blocks they held, and anchors again at the cursor's row.
    /// Costs one walk of the scrollback's pages, so it runs once per read of output, not per
    /// frame.
    pub(super) fn sync_lines(&mut self) {
        if !self.primary() {
            return;
        }
        if let Some((anchor, line)) = &self.anchor {
            match anchor.point(PointSpace::Screen) {
                Ok(Some(p)) => self.first = line.saturating_sub(u64::from(p.y)),
                // The anchored row went, along with everything above it: more output than the
                // scrollback holds arrived at once. The blocks went with it, and lines count on
                // from past it.
                _ => {
                    self.blocks.clear();
                    self.first = line + 1;
                }
            }
        }
        let Ok(y) = self.term.cursor_y() else { return };
        let Some((line, _)) = self.cursor_line() else { return };
        self.anchor = self
            .term
            .track_grid_ref(Point::Active(PointCoordinate { x: 0, y: u32::from(y) }))
            .ok()
            .map(|r| (r, line));
        self.blocks.trim(self.first);
    }

    /// The command line or the output of block `id`, the last finished one when `None`.
    pub(super) fn block_text(&self, what: BlockText, id: Option<u64>) -> Option<String> {
        let block = self.blocks.pick(id)?;
        match what {
            BlockText::Command => block.command.clone(),
            BlockText::Output => {
                let (from, to) = block.output_lines()?;
                if to <= from {
                    return Some(String::new());
                }
                let cols = self.term.cols().ok()?;
                text(&self.term, self.first, (from, 0), (to - 1, cols.saturating_sub(1)))
            }
        }
    }

    /// The command blocks on the screen.
    pub(super) fn shown_blocks(&self, viewport: Viewport) -> Vec<Shown> {
        if !self.primary() {
            return Vec::new();
        }
        let cursor = self.cursor_line().map_or(u64::MAX - 1, |(line, _)| line);
        self.blocks.shown(self.first + viewport.offset, viewport.len, cursor)
    }
}
