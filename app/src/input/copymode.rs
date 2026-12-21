//! Copy mode, ⌘⇧C: a cursor on the screen that the keyboard moves (arrows or h j k l, w and b
//! by words, 0 and $ to the line's edges, g and G to the top and bottom), v starts a selection
//! by characters and V by lines (Shift with an arrow starts one too), y or Return copies it and
//! Escape leaves. The selection is the pane's own, drawn as a mouse selection is.

use crate::chrome::tokens::radius;
use rune::{Align, El, Key, KeyEvent, Side, row, text};

use crate::chrome::{PAD_X, PAD_Y};
use crate::panes::Pane;
use crate::selection::{Point, SPACER, Selection, Unit};
use crate::theme::{color, p};

/// Copy mode's state: where its cursor is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopyMode {
    pub cursor: Point,
}

/// What a key did in copy mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Keep,
    Exit,
    Copy(String),
}

/// Starts copy mode on `pane` with its cursor where the terminal's is.
pub fn open(pane: &mut Pane) {
    let last = (pane.rows.len() as u16).saturating_sub(1);
    let cursor = (pane.cursor.0.min(pane.cols.saturating_sub(1)), pane.cursor.1.min(last));
    pane.copy = Some(CopyMode { cursor });
    pane.selection = None;
}

/// Leaves copy mode, dropping its selection.
pub fn close(pane: &mut Pane) {
    pane.copy = None;
    pane.selection = None;
}

/// Handles a key in copy mode; every key stays in it.
pub fn on_key(pane: &mut Pane, ev: &KeyEvent) -> Outcome {
    let Some(mode) = pane.copy else {
        return Outcome::Exit;
    };
    let (x, y) = mode.cursor;
    let last_col = pane.cols.saturating_sub(1);
    let last_row = (pane.rows.len() as u16).saturating_sub(1);
    let line = pane.lines.get(usize::from(y)).map_or(&[][..], Vec::as_slice);
    let ch = match &ev.key {
        Key::Text(t) if !ev.mods.cmd && !ev.mods.ctrl => t.chars().next(),
        _ => None,
    };
    let arrow = matches!(ev.key, Key::Left | Key::Right | Key::Up | Key::Down);
    if arrow && ev.mods.shift && pane.selection.is_none() {
        pane.selection = Some(Selection::new(mode.cursor, Unit::Cell));
    }
    let to = match (&ev.key, ch) {
        (Key::Escape, _) | (_, Some('q')) => {
            close(pane);
            return Outcome::Exit;
        }
        (Key::Enter, _) | (_, Some('y')) => {
            let text = pane.selected_text();
            close(pane);
            return text.filter(|t| !t.is_empty()).map_or(Outcome::Exit, Outcome::Copy);
        }
        (_, Some('v')) => {
            toggle(pane, Unit::Cell);
            return Outcome::Keep;
        }
        (_, Some('V')) => {
            toggle(pane, Unit::Line);
            return Outcome::Keep;
        }
        (Key::Left, _) | (_, Some('h')) => (x.saturating_sub(1), y),
        (Key::Right, _) | (_, Some('l')) => ((x + 1).min(last_col), y),
        (Key::Up, _) | (_, Some('k')) => (x, y.saturating_sub(1)),
        (Key::Down, _) | (_, Some('j')) => (x, (y + 1).min(last_row)),
        (Key::Home, _) | (_, Some('0')) => (0, y),
        (Key::End, _) | (_, Some('$')) => (last_text(line).unwrap_or(0), y),
        (_, Some('w')) => next_word(&pane.lines, (x, y)),
        (_, Some('b')) => prev_word(&pane.lines, (x, y)),
        (_, Some('g')) => (0, 0),
        (_, Some('G')) => (0, last_row),
        _ => return Outcome::Keep,
    };
    pane.copy = Some(CopyMode { cursor: to });
    if let Some(sel) = &mut pane.selection {
        sel.head = to;
    }
    Outcome::Keep
}

/// Starts a selection by `unit` at the cursor, or drops the one there is.
fn toggle(pane: &mut Pane, unit: Unit) {
    let Some(mode) = pane.copy else { return };
    pane.selection = match pane.selection {
        Some(sel) if sel.unit == unit => None,
        Some(sel) => Some(Selection { unit, ..sel }),
        None => Some(Selection::new(mode.cursor, unit)),
    };
}

/// The last column with text on `line`.
fn last_text(line: &[char]) -> Option<u16> {
    line.iter()
        .rposition(|c| !c.is_whitespace() && *c != SPACER)
        .map(|x| x as u16)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == SPACER
}

/// The start of the next word after `at`, on a later row when the row has none.
fn next_word(lines: &[Vec<char>], (x, y): Point) -> Point {
    let mut x = usize::from(x);
    let mut y = usize::from(y);
    let mut in_word = lines.get(y).and_then(|l| l.get(x)).is_some_and(|c| is_word(*c));
    loop {
        let Some(line) = lines.get(y) else {
            return (0, (lines.len().saturating_sub(1)) as u16);
        };
        x += 1;
        while x < line.len() {
            let word = is_word(line[x]);
            if word && !in_word {
                return (x as u16, y as u16);
            }
            in_word = word;
            x += 1;
        }
        if y + 1 >= lines.len() {
            return (line.len().saturating_sub(1) as u16, y as u16);
        }
        y += 1;
        x = 0;
        in_word = false;
        if lines[y].first().is_some_and(|c| is_word(*c)) {
            return (0, y as u16);
        }
    }
}

/// The start of the word before `at`, on an earlier row when the row has none.
fn prev_word(lines: &[Vec<char>], (x, y): Point) -> Point {
    let mut x = usize::from(x);
    let mut y = usize::from(y);
    loop {
        let line = lines.get(y).map_or(&[][..], Vec::as_slice);
        let mut i = x.min(line.len());
        while i > 0 && !is_word(line[i - 1]) {
            i -= 1;
        }
        if i > 0 {
            while i > 0 && is_word(line[i - 1]) {
                i -= 1;
            }
            return (i as u16, y as u16);
        }
        if y == 0 {
            return (0, 0);
        }
        y -= 1;
        x = lines.get(y).map_or(0, Vec::len);
    }
}

/// The copy-mode hint over the top-right corner of a grid `width` points wide at `origin`.
pub fn view(pane: &Pane, origin: (f32, f32), width: f32) -> Option<El> {
    pane.copy?;
    let hint = if pane.selection.is_some() {
        crate::t!("copymode.hint-selected")
    } else {
        crate::t!("copymode.hint")
    };
    let rect = [origin.0 + width - PAD_X, origin.1 + PAD_Y, 0.0, 0.0];
    Some(
        row()
            .key("copy-mode")
            .anchored_rect(rect, Side::Left, Align::Start, 0.0)
            .h(22.0)
            .px(8.0)
            .center_y()
            .radius(radius::MD)
            .fill(color(p().bar))
            .border(1.0, color(p().line))
            .child(text(hint).font(crate::tab::style()).color(color(p().dim))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::Tab;
    use rune::Mods;

    fn key(key: Key, shift: bool) -> KeyEvent {
        KeyEvent {
            key,
            mods: Mods {
                shift,
                ..Mods::default()
            },
        }
    }

    fn typed(c: &str) -> KeyEvent {
        key(Key::Text(c.into()), false)
    }

    fn pane(rows: &[&str]) -> Tab {
        let mut tab = Tab::new(Vec::new(), None, (20, rows.len() as u16));
        tab.lines = rows.iter().map(|r| format!("{r:<20}").chars().collect()).collect();
        tab.cursor = (2, 1);
        tab
    }

    #[test]
    fn keys_move_select_and_copy() {
        let mut tab = pane(&["one two three", "$ cargo build", ""]);
        open(&mut tab);
        assert_eq!(tab.copy.unwrap().cursor, (2, 1));
        on_key(&mut tab, &typed("v"));
        for _ in 0..4 {
            on_key(&mut tab, &typed("l"));
        }
        assert_eq!(on_key(&mut tab, &typed("y")), Outcome::Copy("cargo".into()));
        assert!(tab.copy.is_none() && tab.selection.is_none());
    }

    #[test]
    fn shift_arrows_select_and_v_line_selects_whole_rows() {
        let mut tab = pane(&["one two three", "$ cargo build", ""]);
        open(&mut tab);
        on_key(&mut tab, &key(Key::Up, true));
        on_key(&mut tab, &key(Key::Left, true));
        assert_eq!(tab.selection.unwrap().text(&tab.lines), "ne two three\n$ c");
        on_key(&mut tab, &typed("V"));
        assert_eq!(
            on_key(&mut tab, &key(Key::Enter, false)),
            Outcome::Copy("one two three\n$ cargo build".into())
        );
    }

    #[test]
    fn words_and_line_edges() {
        let lines: Vec<Vec<char>> = ["one two", "  three"].iter().map(|r| r.chars().collect()).collect();
        assert_eq!(next_word(&lines, (0, 0)), (4, 0));
        assert_eq!(next_word(&lines, (4, 0)), (2, 1));
        assert_eq!(prev_word(&lines, (2, 1)), (4, 0));
        assert_eq!(prev_word(&lines, (6, 0)), (4, 0));
        assert_eq!(prev_word(&lines, (0, 0)), (0, 0));
        let mut tab = pane(&["one two   ", "x"]);
        open(&mut tab);
        on_key(&mut tab, &typed("k"));
        on_key(&mut tab, &typed("$"));
        assert_eq!(tab.copy.unwrap().cursor, (6, 0));
        on_key(&mut tab, &typed("0"));
        assert_eq!(tab.copy.unwrap().cursor, (0, 0));
        assert_eq!(on_key(&mut tab, &key(Key::Escape, false)), Outcome::Exit);
        assert!(tab.copy.is_none());
    }
}
