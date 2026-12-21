//! The grid's text style and the rows built from what the terminal publishes.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::text::Span;
use rune::{GridRow, TextStyle};

use crate::selection;
use crate::theme::{Rgb, cell_h, color, glyph_size, readable, tint_in};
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

/// A highlight over columns `from..to` of a row: the selection, a search match, a quick select
/// match or the copy-mode cursor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lit {
    pub from: u16,
    pub to: u16,
    pub fill: Rgb,
    /// The contrast the text keeps on the fill: text that falls short takes the palette's
    /// text or background color, whichever reads better.
    pub min: f64,
    /// Laid over the cells' own backgrounds, so they still show through, rather than
    /// hiding them.
    pub tint: bool,
}

/// The row to draw for `p`, with the highlights in `lit` drawn over its own fills, their text
/// kept readable, and the columns in `underline` underlined.
pub fn grid_row(p: &PlainRow, lit: &[Lit], underline: Option<(u16, u16)>) -> GridRow {
    if !lit.is_empty() || underline.is_some() {
        return lit_row(p, lit, underline);
    }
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
    let mut row = GridRow::new(p.text.clone(), spans, style()).byte_order(true);
    for &(a, b, c) in &p.fills {
        row = row.fill(a, b, color(c));
    }
    for (x, width, text, c) in &p.pinned {
        row = row.cell(*x, *width, text.clone(), style(), color(*c));
    }
    row
}

/// [`grid_row`] for a row with highlights: column by column, the fill on top decides the
/// color the text is drawn in.
fn lit_row(p: &PlainRow, lit: &[Lit], underline: Option<(u16, u16)>) -> GridRow {
    let fg = crate::theme::p().fg;
    let starts: Vec<usize> = p.text.char_indices().map(|(i, _)| i).collect();
    let n = starts.len();
    let byte = |x: usize| starts.get(x).copied().unwrap_or(p.text.len());
    let cols = |a: u16, b: u16| usize::from(a).min(n)..usize::from(b).min(n);
    let mut own: Vec<Option<Rgb>> = vec![None; n];
    for &(a, b, c) in &p.fills {
        own[cols(a, b)].fill(Some(c));
    }
    // Each column's own text color, for the highlights to keep readable.
    let mut own_ink: Vec<Rgb> = vec![fg; n];
    let col = |b: usize| starts.partition_point(|&s| s < b);
    for t in &p.spans {
        own_ink[col(t.start)..col(t.end)].fill(t.fg);
    }
    for &(x, _, _, c) in &p.pinned {
        if let Some(slot) = own_ink.get_mut(usize::from(x)) {
            *slot = c;
        }
    }
    // The fill on top of each column and the color its text takes there.
    let mut top: Vec<Option<(Rgb, Rgb)>> = vec![None; n];
    for l in lit {
        for x in cols(l.from, l.to) {
            top[x] = Some(match own[x] {
                Some(c) if l.tint => tint_in(crate::theme::p(), c, l.fill, own_ink[x], l.min),
                _ => (l.fill, readable(own_ink[x], l.fill, l.min)),
            });
        }
    }
    let ink = |x: usize, c: Rgb| top.get(x).copied().flatten().map_or(c, |(_, i)| i);
    let linked = |x: usize| underline.is_some_and(|(a, b)| (usize::from(a)..usize::from(b)).contains(&x));
    let mut spans: Vec<Span> = Vec::new();
    let mut runs = p.spans.iter().peekable();
    let mut run: Option<(usize, Rgb, bool, bool, Option<Rgb>)> = None;
    let close = |run: Option<(usize, Rgb, bool, bool, Option<Rgb>)>, end: usize, spans: &mut Vec<Span>| {
        if let Some((a, c, bold, italic, under)) = run {
            let mut s = Span::new(byte(a), byte(end));
            s.color = Some(color(c));
            s.italic = italic;
            s.underline = under.map(color);
            spans.push(if bold { s.bold() } else { s });
        }
    };
    for x in 0..n {
        let at = byte(x);
        while runs.peek().is_some_and(|t| t.end <= at) {
            runs.next();
        }
        let (c, bold, italic, under) = match runs.peek() {
            Some(t) if t.start <= at => (t.fg, t.bold, t.italic, t.underline),
            _ => (fg, false, false, None),
        };
        let c = ink(x, c);
        let under = if linked(x) { Some(c) } else { under };
        let style = (c, bold, italic, under);
        if run.is_none_or(|(_, rc, rb, ri, ru)| (rc, rb, ri, ru) != style) {
            close(run, x, &mut spans);
            run = Some((x, c, bold, italic, under));
        }
    }
    close(run, n, &mut spans);

    let mut row = GridRow::new(p.text.clone(), spans, style()).byte_order(true);
    for &(a, b, c) in &p.fills {
        row = row.fill(a, b, color(c));
    }
    let mut x = 0;
    while x < n {
        let Some((f, _)) = top[x] else {
            x += 1;
            continue;
        };
        let a = x;
        while x < n && top[x].is_some_and(|(g, _)| g == f) {
            x += 1;
        }
        row = row.fill(a as u16, x as u16, color(f));
    }
    for (x, width, text, c) in &p.pinned {
        row = row.cell(*x, *width, text.clone(), style(), color(ink(usize::from(*x), *c)));
    }
    row
}
