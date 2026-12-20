//! The grid's text style and the rows built from what the terminal publishes.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::text::Span;
use rune::{GridRow, TextStyle};

use crate::selection;
use crate::theme::{Rgb, cell_h, color, glyph_size};
use crate::vt::PlainRow;

/// Whether the grid joins character sequences such as `->` and `!=` into ligatures; the
/// `ligatures` setting; panes restyle their rows when it changes.
pub static LIGATURES: AtomicBool = AtomicBool::new(true);

/// The grid's text style. The families are named rather than Rune's mono slot, which always
/// turns ligatures off.
pub fn style() -> TextStyle {
    let features = if LIGATURES.load(Ordering::Relaxed) {
        "'calt' 1, 'liga' 1"
    } else {
        "'calt' 0, 'liga' 0, 'clig' 0"
    };
    TextStyle::new(glyph_size(), 400.0)
        .family(rune::Family::Named(crate::theme::families()))
        .lh(cell_h())
        .features(features)
}

pub fn empty_row() -> GridRow {
    GridRow::new(String::new(), Vec::new(), style())
}

/// Rows already built, by content without their line, while some screen still shows them.
/// Scrolling moves every row to another line; a row found here keeps the layout Rune shaped for
/// it, so only rows new to the screen are shaped again. Wide and multi-codepoint cells are
/// shaped one by one, so reshaping a screen of them costs far more than plain text.
#[derive(Default)]
pub struct Shaped(pub(crate) HashMap<PlainRow, Rc<GridRow>>);

impl Shaped {
    /// The row to draw for `p`, the one already built for the same content when there is one.
    pub fn row(&mut self, p: &PlainRow) -> Rc<GridRow> {
        let key = PlainRow { y: 0, ..p.clone() };
        self.0
            .entry(key)
            .or_insert_with(|| Rc::new(grid_row(p, &[], None)))
            .clone()
    }

    /// Forgets the rows nothing else holds any more.
    pub fn trim(&mut self) {
        self.0.retain(|_, row| Rc::strong_count(row) > 1);
    }
}

/// Each column's character: the first of a pinned cell's text in its column, and
/// [`selection::SPACER`] in the columns after it that a wide cell covers.
pub fn chars(p: &PlainRow) -> Vec<char> {
    let mut line: Vec<char> = p.text.chars().collect();
    for (x, width, text, _) in &p.pinned {
        let x = usize::from(*x);
        if let (Some(slot), Some(c)) = (line.get_mut(x), text.chars().next()) {
            *slot = c;
        }
        for slot in line.iter_mut().skip(x + 1).take(usize::from(*width).saturating_sub(1)) {
            *slot = selection::SPACER;
        }
    }
    line
}

/// The row to draw for `p`, with the column ranges in `lit` drawn over its own fills and the
/// columns in `underline` underlined.
pub fn grid_row(p: &PlainRow, lit: &[(u16, u16, Rgb)], underline: Option<(u16, u16)>) -> GridRow {
    // Text in the default color gets a span of its own too: a row draws unstyled text in
    // Rune's text color, not the theme's.
    let fg = crate::theme::p().fg;
    let plain = |a: usize, b: usize| {
        let mut s = Span::new(a, b);
        s.color = Some(color(fg));
        s
    };
    let mut spans: Vec<Span> = Vec::with_capacity(p.spans.len() * 2 + 1);
    let mut at = 0;
    for t in &p.spans {
        if t.start > at {
            spans.push(plain(at, t.start));
        }
        let mut s = Span::new(t.start, t.end);
        s.color = Some(color(t.fg));
        s.italic = t.italic;
        s.underline = t.underline.map(color);
        spans.push(if t.bold { s.bold() } else { s });
        at = at.max(t.end);
    }
    if p.text.len() > at {
        spans.push(plain(at, p.text.len()));
    }
    if let Some((a, b)) = underline {
        let byte = |col: u16| {
            p.text
                .char_indices()
                .nth(usize::from(col))
                .map_or(p.text.len(), |(i, _)| i)
        };
        let mut s = Span::new(byte(a), byte(b));
        s.underline = Some(color(fg));
        spans.push(s);
    }
    let mut row = GridRow::new(p.text.clone(), spans, style()).byte_order(true);
    for &(a, b, c) in &p.fills {
        row = row.fill(a, b, color(c));
    }
    for &(a, b, c) in lit {
        row = row.fill(a, b, color(c));
    }
    for (x, width, text, c) in &p.pinned {
        row = row.cell(*x, *width, text.clone(), style(), color(*c));
    }
    row
}
