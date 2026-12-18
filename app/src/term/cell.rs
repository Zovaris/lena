//! Reading cells and turning a row of them into the [`PlainRow`] the UI draws.

use ghostty_vt::screen::CellWide;
use ghostty_vt::style::{RgbColor, StyleColor, Underline};

use super::types::{PlainRow, TextSpan};
use crate::theme::{Rgb, p};

/// One cell, resolved to what the UI draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    pub fg: Rgb,
    pub bg: Rgb,
    pub bold: bool,
    pub italic: bool,
    /// The underline's color, when underlined.
    pub underline: Option<Rgb>,
    pub wide: bool,
}

pub(super) fn read_cell(cell: &ghostty_vt::render::CellIteration<'_>) -> ghostty_vt::error::Result<Cell> {
    let style = cell.style()?;
    let to = |c: RgbColor| [c.r, c.g, c.b];
    let mut fg = cell.fg_color()?.map_or(p().fg, to);
    let mut bg = cell.bg_color()?.map_or(p().bg, to);
    if style.inverse {
        std::mem::swap(&mut fg, &mut bg);
    }
    if style.faint {
        fg = mix(fg, bg);
    }
    let underline = (style.underline != Underline::None).then(|| match style.underline_color {
        StyleColor::Rgb(c) => to(c),
        StyleColor::Palette(i) => p().ansi.get(usize::from(i.0)).copied().unwrap_or(fg),
        StyleColor::None => fg,
    });
    let wide = cell.raw_cell().and_then(|c| c.wide()).unwrap_or(CellWide::Narrow);
    let mut text = String::new();
    if !style.invisible && !matches!(wide, CellWide::SpacerTail | CellWide::SpacerHead) {
        cell.graphemes_utf8(&mut text)?;
    }
    Ok(Cell {
        text,
        fg,
        bg,
        bold: style.bold,
        italic: style.italic,
        underline,
        wide: wide == CellWide::Wide,
    })
}

/// The color halfway between `a` and `b`: dim text over its background.
pub(super) fn mix(a: Rgb, b: Rgb) -> Rgb {
    let half = |i: usize| ((u16::from(a[i]) + u16::from(b[i])) / 2) as u8;
    [half(0), half(1), half(2)]
}

/// Turns a row of cells into one line of text with color spans and background fills. Wide and
/// multi-codepoint cells become pinned cells over a space, so every column stays one cell wide.
pub fn plain_row(y: u16, cells: &[Cell]) -> PlainRow {
    let mut text = String::with_capacity(cells.len());
    let mut starts = Vec::with_capacity(cells.len());
    let mut pinned = Vec::new();
    for (x, c) in cells.iter().enumerate() {
        starts.push(text.len());
        if c.wide || c.text.chars().count() > 1 {
            pinned.push((x as u16, if c.wide { 2 } else { 1 }, c.text.clone(), c.fg));
            text.push(' ');
        } else if c.text.is_empty() {
            text.push(' ');
        } else {
            text.push_str(&c.text);
        }
    }
    let end = |j: usize| starts.get(j).copied().unwrap_or(text.len());
    let mut spans = Vec::new();
    let same =
        |a: &Cell, b: &Cell| a.fg == b.fg && a.bold == b.bold && a.italic == b.italic && a.underline == b.underline;
    for (i, j) in runs(cells, same) {
        let c = &cells[i];
        if c.fg != p().fg || c.bold || c.italic || c.underline.is_some() {
            spans.push(TextSpan {
                start: starts[i],
                end: end(j),
                fg: c.fg,
                bold: c.bold,
                italic: c.italic,
                underline: c.underline,
            });
        }
    }
    let mut fills = Vec::new();
    for (i, j) in runs(cells, |a, b| a.bg == b.bg) {
        if cells[i].bg != p().bg {
            fills.push((i as u16, j as u16, cells[i].bg));
        }
    }
    PlainRow {
        y,
        text,
        spans,
        fills,
        pinned,
        links: Vec::new(),
    }
}

/// Half-open index ranges of consecutive cells that `same` groups together.
fn runs(cells: &[Cell], same: impl Fn(&Cell, &Cell) -> bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < cells.len() {
        let mut j = i + 1;
        while j < cells.len() && same(&cells[i], &cells[j]) {
            j += 1;
        }
        out.push((i, j));
        i = j;
    }
    out
}
