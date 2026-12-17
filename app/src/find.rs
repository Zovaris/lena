//! The find bar: ⌘F opens it over the top-right of the grid, typing searches the scrollback,
//! Return and ⌘G go to the next older match, Shift+Return and ⌘⇧G to the next newer one, and
//! Escape closes it. The terminal thread searches; the UI only draws what it found.

use rune::{Align, El, Key, KeyEvent, Side, row, text};

use crate::chrome::PAD;
use crate::panes::Pane;
#[cfg(test)]
use crate::tab::Tab;
use crate::theme::{BAR, DIM, FAINT, FG, LINE, Rgb, WARN, color};
use crate::vt::{Find, Mark};

/// Background of a match.
pub const MATCH: Rgb = [0x5a, 0x4e, 0x2e];
/// Background of the selected match.
pub const CURRENT: Rgb = [0xb0, 0x80, 0x30];

/// The find bar's state: what is typed in it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FindBar {
    pub query: String,
}

/// The fill drawn under a match on its row.
pub fn fill(m: &Mark) -> (u16, u16, Rgb) {
    (m.from, m.to, if m.current { CURRENT } else { MATCH })
}

/// Opens the find bar on `tab`, or keeps it open with its query.
pub fn open(tab: &mut Pane) {
    if tab.find.is_none() {
        tab.find = Some(FindBar::default());
    }
}

/// Closes the find bar and ends the search.
pub fn close(tab: &mut Pane) {
    tab.find = None;
    tab.found = None;
    if let Some(term) = &tab.term {
        term.find(Find::Close);
    }
}

/// Moves to the next older match, or the next newer one when `newer`.
pub fn step(tab: &Pane, newer: bool) {
    if let Some(term) = tab.term.as_ref().filter(|_| tab.find.is_some()) {
        term.find(if newer { Find::Prev } else { Find::Next });
    }
}

/// Adds `text` to the query.
pub fn type_text(tab: &mut Pane, text: &str) {
    let Some(bar) = &mut tab.find else { return };
    bar.query.extend(text.chars().filter(|c| !c.is_control()));
    search(tab);
}

fn search(tab: &Pane) {
    if let (Some(bar), Some(term)) = (&tab.find, &tab.term) {
        term.find(Find::Query(bar.query.clone()));
    }
}

/// Handles a key while the find bar is open; every key stays in the bar.
pub fn on_key(tab: &mut Pane, ev: &KeyEvent) {
    match &ev.key {
        Key::Escape => close(tab),
        Key::Enter => step(tab, ev.mods.shift),
        Key::Backspace => {
            if let Some(bar) = &mut tab.find
                && bar.query.pop().is_some()
            {
                search(tab);
            }
        }
        Key::Text(t) if !ev.mods.ctrl => type_text(tab, t),
        _ => {}
    }
}

/// The bar, out of flow over the top-right corner of a grid `width` points wide at `origin`.
pub fn view(tab: &Pane, origin: (f32, f32), width: f32) -> Option<El> {
    let bar = tab.find.as_ref()?;
    let font = || crate::tab::style();
    let (status, ink) = match &tab.found {
        _ if bar.query.is_empty() => (String::new(), FAINT),
        Some(f) if f.total == 0 && f.searching => ("…".into(), FAINT),
        Some(f) if f.total == 0 => ("no matches".into(), WARN),
        Some(f) => {
            let more = if f.searching { "+" } else { "" };
            match f.current {
                Some(i) => (format!("{i}/{}{more}", f.total), DIM),
                None => (format!("{}{more}", f.total), DIM),
            }
        }
        None => ("…".into(), FAINT),
    };
    let query = if bar.query.is_empty() {
        text("find").font(font()).color(color(FAINT))
    } else {
        text(bar.query.as_str()).font(font()).color(color(FG))
    };
    let caret = rune::el().size(1.0, 14.0).fill(color(FG));
    let rect = [origin.0 + width - PAD, origin.1 + PAD, 0.0, 0.0];
    Some(
        row()
            .key("find")
            .anchored_rect(rect, Side::Left, Align::Start, 0.0)
            .h(26.0)
            .px(10.0)
            .gap(8.0)
            .center_y()
            .radius(6.0)
            .fill(color(BAR))
            .border(1.0, color(LINE))
            .child(
                row()
                    .key("find-query")
                    .min_w(160.0)
                    .center_y()
                    .child(query)
                    .child(caret),
            )
            .child(text(status).key("find-status").font(font()).color(color(ink))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

    fn press(key: Key, shift: bool) -> KeyEvent {
        KeyEvent {
            key,
            mods: Mods {
                shift,
                ..Mods::default()
            },
        }
    }

    #[test]
    fn the_bar_edits_its_query_and_closes_on_escape() {
        let mut tab = Tab::new(Vec::new(), None, (10, 2));
        open(&mut tab);
        on_key(&mut tab, &press(Key::Text("ab".into()), false));
        on_key(&mut tab, &press(Key::Backspace, false));
        type_text(&mut tab, "c\n");
        assert_eq!(tab.find.as_ref().map(|b| b.query.as_str()), Some("ac"));
        on_key(&mut tab, &press(Key::Escape, false));
        assert_eq!((tab.find.is_none(), tab.found.is_none()), (true, true));
    }

    #[test]
    fn the_selected_match_stands_out() {
        let mark = Mark {
            y: 0,
            from: 2,
            to: 5,
            current: false,
        };
        assert_eq!(fill(&mark), (2, 5, MATCH));
        assert_eq!(fill(&Mark { current: true, ..mark }), (2, 5, CURRENT));
    }
}
