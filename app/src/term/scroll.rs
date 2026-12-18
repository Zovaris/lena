//! Moving the screen through the scrollback: by lines, pages, prompts or failed commands.

use ghostty_vt::screen::RowSemanticPrompt;
use ghostty_vt::terminal::{Point, PointCoordinate, PointSpace, ScrollViewport};

use super::screen::Screen;
use super::types::Scroll;

impl Screen {
    pub(super) fn scroll(&mut self, scroll: Scroll) -> ghostty_vt::error::Result<()> {
        let page = self.term.rows()?.saturating_sub(1).max(1) as isize;
        self.term.scroll_viewport(match scroll {
            Scroll::Lines(n) => ScrollViewport::Delta(n),
            Scroll::Pages(n) => ScrollViewport::Delta(n * page),
            Scroll::Prompts(n) => match self.prompt(n)? {
                Some(row) => ScrollViewport::Row(row as usize),
                None if n > 0 => ScrollViewport::Bottom,
                None => return Ok(()),
            },
            Scroll::Failed(n) => {
                let Some(top) = self.top()? else { return Ok(()) };
                // From the bottom, the newest failure counts as above, even when on screen.
                let line = match self.cursor_line() {
                    Some((cursor, _)) if n < 0 && self.term.is_viewport_active().unwrap_or(true) => cursor + 1,
                    _ => self.first + u64::from(top),
                };
                match self.blocks.failed(line, n < 0) {
                    Some(b) if b.prompt >= self.first => ScrollViewport::Row((b.prompt - self.first) as usize),
                    _ => return Ok(()),
                }
            }
        });
        Ok(())
    }

    /// The screen row of the `n`th prompt above (negative) or below the top of the viewport.
    pub(super) fn prompt(&self, n: isize) -> ghostty_vt::error::Result<Option<u32>> {
        let Some(top) = self.top()? else { return Ok(None) };
        let total = self.term.total_rows()? as u32;
        let marked = |y: u32| -> bool {
            self.term
                .grid_ref(Point::Screen(PointCoordinate { x: 0, y }))
                .and_then(|r| r.row()?.semantic_prompt())
                .is_ok_and(|p| p == RowSemanticPrompt::Prompt)
        };
        let starts = |y: &u32| marked(*y) && (*y == 0 || !marked(*y - 1));
        let found = if n < 0 {
            (0..top).rev().filter(starts).nth(n.unsigned_abs() - 1)
        } else {
            (top + 1..total).filter(starts).nth(n.unsigned_abs().saturating_sub(1))
        };
        Ok(found)
    }

    /// The screen row of the top of the viewport.
    pub(super) fn top(&self) -> ghostty_vt::error::Result<Option<u32>> {
        let origin = Point::Viewport(PointCoordinate { x: 0, y: 0 });
        let r = self.term.grid_ref(origin)?;
        Ok(self.term.point_from_grid_ref(&r, PointSpace::Screen)?.map(|p| p.y))
    }
}
