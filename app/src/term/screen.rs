//! The terminal and the iterators that read it into batches. Its OSC 133 marks, scrolling and
//! search live in the sibling `marks`, `scroll` and `search` modules.

use ghostty_vt::render::{CellIterator, Dirty, RowIterator};
use ghostty_vt::screen::{Screen as Buffer, TrackedGridRef};
use ghostty_vt::search::Search;
use ghostty_vt::selection::{FormatOptions, Selection};
use ghostty_vt::style::{Palette, RgbColor};
use ghostty_vt::terminal::{Point, PointCoordinate, ScrollViewport};
use ghostty_vt::{RenderState, Terminal, TerminalOptions};

use super::cell::{Cell, plain_row, read_cell};
use super::types::{Batch, PlainRow, Viewport};
use crate::blocks::Blocks;
use crate::theme::{Rgb, p};

/// The terminal and the iterators that read it.
pub(super) struct Screen {
    pub(super) term: Terminal,
    pub(super) render: RenderState,
    pub(super) rows: RowIterator,
    pub(super) cells: CellIterator,
    /// Cursor row drawn in the last batch, redrawn when the cursor leaves it.
    pub(super) cursor_row: Option<u16>,
    /// The viewport sent in the last batch; every row is sent again when it moves.
    pub(super) viewport: Viewport,
    /// The open search, if any.
    pub(super) search: Option<Search>,
    /// Send every row in the next batch, as after a palette change.
    pub(super) full: bool,
    /// The command blocks, in absolute lines.
    pub(super) blocks: Blocks,
    /// The absolute line of the scrollback's first row.
    pub(super) first: u64,
    /// A row that follows the scrollback as it is trimmed, and its absolute line, which keeps
    /// [`Self::first`] right.
    pub(super) anchor: Option<(TrackedGridRef, u64)>,
    /// Whether the shell has finished drawing its first prompt.
    pub(super) prompted: bool,
}

impl Screen {
    /// A terminal of `cols` × `rows` that keeps about `scrollback` rows of history.
    pub(super) fn new(cols: u16, rows: u16, scrollback: usize) -> ghostty_vt::error::Result<Self> {
        let mut term = Terminal::new(TerminalOptions {
            cols,
            rows,
            max_scrollback: if scrollback == 0 { 0 } else { usize::MAX },
        })?;
        if scrollback > 0 {
            term.set_scrollback_max_lines(Some(scrollback))?;
        }
        let mut screen = Self {
            term,
            render: RenderState::new()?,
            rows: RowIterator::new()?,
            cells: CellIterator::new()?,
            cursor_row: None,
            viewport: Viewport::default(),
            search: None,
            full: false,
            blocks: Blocks::default(),
            first: 0,
            anchor: None,
            prompted: false,
        };
        screen.colors()?;
        Ok(screen)
    }

    /// Sets the terminal's default colors and palette from the theme in use.
    pub(super) fn colors(&mut self) -> ghostty_vt::error::Result<()> {
        let term = &mut self.term;
        let p = p();
        term.set_default_fg_color(Some(rgb(p.fg)))?;
        term.set_default_bg_color(Some(rgb(p.bg)))?;
        term.set_default_cursor_color(Some(rgb(p.cursor)))?;
        let mut palette = term.default_color_palette()?;
        for (slot, c) in palette.0.iter_mut().zip(p.ansi) {
            *slot = rgb(c);
        }
        term.set_default_color_palette(Some(Palette(palette.0)))?;
        Ok(())
    }

    /// Moves the screen to the newest rows; true when it was scrolled back.
    pub(super) fn jump_to_bottom(&mut self) -> bool {
        if self.term.is_viewport_active().unwrap_or(true) {
            return false;
        }
        self.term.scroll_viewport(ScrollViewport::Bottom);
        true
    }

    /// Erases the scrollback, and the screen too on the primary screen, the cursor going home.
    pub(super) fn clear(&mut self) {
        self.term.scroll_viewport(ScrollViewport::Bottom);
        if self.term.active_screen().is_ok_and(|s| s == Buffer::Primary) {
            self.term.vt_write(b"\x1b[H\x1b[2J");
        }
        self.term.vt_write(b"\x1b[3J");
        self.blocks.clear();
        self.sync_lines();
    }

    pub(super) fn primary(&self) -> bool {
        self.term.active_screen().is_ok_and(|s| s == Buffer::Primary)
    }

    /// Rows that changed since the last call, the cursor drawn as an inverted cell.
    pub(super) fn changed(&mut self) -> ghostty_vt::error::Result<Batch> {
        let cols = self.term.cols()?;
        let rows = self.term.rows()?;
        let bar = self.term.scrollbar()?;
        let viewport = Viewport {
            offset: bar.offset,
            total: bar.total,
            len: bar.len,
        };
        let moved = std::mem::replace(&mut self.viewport, viewport) != viewport;
        let found = self.found(cols)?;
        let snap = self.render.update(&self.term)?;
        let full = std::mem::take(&mut self.full) || moved || snap.dirty()? == Dirty::Full;
        let cursor = match snap.cursor_viewport()? {
            Some(c) if snap.cursor_visible()? => Some((c.x, c.y)),
            _ => None,
        };
        let previous = std::mem::replace(&mut self.cursor_row, cursor.map(|c| c.1));
        let mut it = self.rows.update(&snap)?;
        let mut changed = Vec::new();
        let mut cells: Vec<Cell> = Vec::with_capacity(usize::from(cols));
        let mut y = 0u16;
        while let Some(row) = it.next() {
            let has_cursor = cursor.is_some_and(|c| c.1 == y);
            if full || row.dirty().unwrap_or(true) || has_cursor || previous == Some(y) {
                cells.clear();
                let linked = row.raw_row().and_then(|r| r.has_hyperlink()).unwrap_or(false);
                let mut links: Vec<(u16, u16, String)> = Vec::new();
                let mut ci = self.cells.update(row)?;
                while let Some(cell) = ci.next() {
                    let x = cells.len() as u16;
                    if linked
                        && cell.raw_cell().and_then(|c| c.has_hyperlink()).unwrap_or(false)
                        && let Some(uri) = hyperlink(&self.term, x, y)
                    {
                        match links.last_mut() {
                            Some((_, end, last)) if *end == x && *last == uri => *end = x + 1,
                            _ => links.push((x, x + 1, uri)),
                        }
                    }
                    cells.push(read_cell(cell)?);
                }
                if let Some((x, _)) = cursor.filter(|_| has_cursor)
                    && let Some(c) = cells.get_mut(usize::from(x))
                {
                    c.fg = c.bg;
                    c.bg = p().cursor;
                }
                changed.push(PlainRow {
                    links,
                    ..plain_row(y, &cells)
                });
                row.set_dirty(false).ok();
            }
            y += 1;
        }
        snap.clean().ok();
        Ok(Batch {
            cols,
            rows,
            changed,
            cursor,
            viewport,
            found,
            signals: Vec::new(),
            blocks: self.shown_blocks(viewport),
        })
    }
}

/// The text from absolute line and column `from` to `to`, both included, soft-wrapped lines
/// joined and trailing blanks trimmed; `first` is the absolute line of the scrollback's first
/// row. `None` when either end has left the scrollback.
pub(super) fn text(term: &Terminal, first: u64, from: (u64, u16), to: (u64, u16)) -> Option<String> {
    let at = |(line, x): (u64, u16)| {
        let y = u32::try_from(line.checked_sub(first)?).ok()?;
        term.grid_ref(Point::Screen(PointCoordinate { x, y })).ok()
    };
    let selection = Selection::new(at(from)?, at(to)?, false);
    let options = FormatOptions::new()
        .with_selection(&selection)
        .with_unwrap(true)
        .with_trim(true);
    let bytes = term.format_selection_alloc(options).ok()??;
    Some(String::from_utf8_lossy(&bytes).trim_end().to_string())
}

/// The URI of the OSC 8 hyperlink on the viewport cell at `x`, `y`.
fn hyperlink(term: &Terminal, x: u16, y: u16) -> Option<String> {
    let cell = term
        .grid_ref(Point::Viewport(PointCoordinate { x, y: u32::from(y) }))
        .ok()?;
    let mut buf = vec![0; 256];
    let n = match cell.hyperlink_uri(&mut buf) {
        Err(ghostty_vt::error::Error::OutOfSpace { required }) => {
            buf.resize(required, 0);
            cell.hyperlink_uri(&mut buf).ok()?
        }
        r => r.ok()?,
    };
    buf.truncate(n);
    String::from_utf8(buf).ok().filter(|s| !s.is_empty())
}

fn rgb(c: Rgb) -> RgbColor {
    RgbColor {
        r: c[0],
        g: c[1],
        b: c[2],
    }
}
