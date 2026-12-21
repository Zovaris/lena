//! The find bar: ⌘F opens it over the top-right of the grid, typing searches the scrollback,
//! Return and ⌘G go to the next older match, Shift+Return and ⌘⇧G to the next newer one, and
//! Escape closes it. The terminal thread searches; the UI only draws what it found.

use crate::chrome::tokens::radius;
use rune::{Align, El, Key, KeyEvent, Side, row, text};

use crate::chrome::controls::keycap;
use crate::chrome::{PAD_X, PAD_Y};
use crate::panes::Pane;
use crate::panes::rows::Lit;
#[cfg(test)]
use crate::tab::Tab;
use crate::theme::{color, p};
use crate::vt::{Find, Mark};

/// The find bar's state: what is typed in it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FindBar {
    pub query: String,
}

/// The highlight drawn over a match on its row; the current one in a fill of its own, its
/// text in whichever of the palette's text colors reads on it.
pub fn fill(m: &Mark) -> Lit {
    Lit {
        from: m.from,
        to: m.to,
        fill: if m.current { p().found_current } else { p().found },
        min: 4.5,
        tint: false,
    }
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
        _ if bar.query.is_empty() => (String::new(), p().faint),
        Some(f) if f.total == 0 && f.searching => ("…".into(), p().faint),
        Some(f) if f.total == 0 => (crate::t!("find.no-matches").into(), p().warn),
        Some(f) => {
            let more = if f.searching { "+" } else { "" };
            match f.current {
                Some(i) => (format!("{i}/{}{more}", f.total), p().dim),
                None => (format!("{}{more}", f.total), p().dim),
            }
        }
        None => ("…".into(), p().faint),
    };
    let query = if bar.query.is_empty() {
        text(crate::t!("find.placeholder")).font(font()).color(color(p().faint))
    } else {
        text(bar.query.as_str()).font(font()).color(color(p().fg))
    };
    let caret = rune::el().size(1.0, 14.0).fill(color(p().fg));
    let rect = [origin.0 + width - PAD_X, origin.1 + PAD_Y, 0.0, 0.0];
    Some(
        row()
            .key("find")
            .anchored_rect(rect, Side::Left, Align::Start, 0.0)
            .h(26.0)
            .px(10.0)
            .gap(8.0)
            .center_y()
            .radius(radius::MD)
            .fill(color(p().bar))
            .border(1.0, color(p().line))
            .child(
                row()
                    .key("find-query")
                    .min_w(160.0)
                    .center_y()
                    .child(query)
                    .child(caret),
            )
            .child(text(status).key("find-status").font(font()).color(color(ink)))
            .child(
                row()
                    .key("find-keys")
                    .gap(4.0)
                    .center_y()
                    .children(["⏎", "⇧⏎", "esc"].map(keycap)),
            ),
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
        let lit = fill(&mark);
        assert_eq!((lit.from, lit.to, lit.fill), (2, 5, p().found));
        assert_eq!(fill(&Mark { current: true, ..mark }).fill, p().found_current);
    }
}
