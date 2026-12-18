//! The help overlay (⌘/): every keyboard shortcut, read from the actions table so it never
//! disagrees with the keys or the command palette, grouped by category and filtered as you
//! type; then what version runs and a button that checks GitHub for a newer release. Escape, ⌘/
//! or a click outside closes it.

use rune::{El, Key, KeyEvent, Tx, el, icon, row, text};

use crate::State;
use crate::actions::{ACTIONS, Category, Entry, category};
use crate::chrome::controls::shortcut;
use crate::chrome::{icons, mono, ui};
use crate::fuzzy;
use crate::theme::{color, p};
use crate::update::{self, Status};

const W: f32 = 620.0;
/// What a row says in place of the keycap for an action that only runs from the palette.
pub const NO_SHORTCUT: &str = "no shortcut";
const H: f32 = 500.0;

/// The open overlay.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Help {
    pub query: String,
}

/// The shortcuts matching `query` (actions only the palette runs have none), grouped in [`Category::ALL`]'s order; empty groups are
/// left out.
pub fn groups(query: &str) -> Vec<(Category, Vec<&'static Entry>)> {
    let hits = fuzzy::filter(query, ACTIONS, |e| e.title);
    Category::ALL
        .into_iter()
        .filter_map(|c| {
            // Keep the table's order inside a group, so related keys stay together.
            let rows: Vec<&Entry> = ACTIONS
                .iter()
                .filter(|e| category(e.action) == c && hits.iter().any(|h| h.action == e.action))
                .collect();
            (!rows.is_empty()).then_some((c, rows))
        })
        .collect()
}

/// Opens the overlay, or closes it while open.
pub fn toggle(s: &mut State) {
    s.help = match s.help {
        Some(_) => None,
        None => Some(Help::default()),
    };
}

fn close(s: &mut State, tx: &mut Tx) {
    s.help = None;
    tx.blur();
}

/// Starts a check for updates unless one runs.
pub fn check_updates(s: &mut State) {
    if s.update == Status::Checking {
        return;
    }
    s.update = Status::Checking;
    s.check = Some(update::Check::start(s.wake.clone()));
}

/// Takes the answer of a running check; true when there was one.
pub fn poll(s: &mut State) -> bool {
    let Some(status) = s.check.as_ref().and_then(update::Check::result) else {
        return false;
    };
    s.update = status;
    s.check = None;
    true
}

/// A key while the overlay is open: typing filters, Escape closes; every key stays in it.
pub fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(help) = &mut s.help else { return false };
    match &ev.key {
        Key::Escape => close(s, tx),
        Key::Backspace if ev.mods.cmd || ev.mods.alt => help.query.clear(),
        Key::Backspace => {
            help.query.pop();
        }
        Key::Text(t) if !ev.mods.ctrl && !ev.mods.cmd => help.query.extend(t.chars().filter(|c| !c.is_control())),
        _ => {}
    }
    true
}

/// The overlay over a dimmed window, while it is open.
pub fn view(s: &State) -> Option<El> {
    let help = s.help.as_ref()?;
    let close_button = el()
        .key("help-close")
        .w(24.0)
        .h(24.0)
        .radius(6.0)
        .center()
        .hover(color(p().hover))
        .label("Close help")
        .on_press(close)
        .child(icon(&icons::X, 13.0).color(color(p().faint)));
    let header = row()
        .w_full()
        .h(28.0)
        .gap(10.0)
        .center_y()
        .child(
            icon(&icons::KEYBOARD, 16.0)
                .color(color(p().dim))
                .icon_stroke_scale(0.875),
        )
        .child(
            text("Keyboard shortcuts")
                .font(ui(15.0, 600.0))
                .color(color(p().fg))
                .grow(1.0),
        )
        .child(close_button);
    let query = if help.query.is_empty() {
        text("Search shortcuts").font(ui(13.0, 400.0)).color(color(p().faint))
    } else {
        text(help.query.clone()).font(ui(13.0, 400.0)).color(color(p().fg))
    };
    let field = row()
        .key("help-query")
        .w_full()
        .h(32.0)
        .px(10.0)
        .gap(8.0)
        .radius(6.0)
        .center_y()
        .border(1.0, color(p().line))
        .role("searchbox")
        .label("Search shortcuts")
        .child(
            icon(&icons::SEARCH, 14.0)
                .color(color(p().faint))
                .icon_stroke_scale(0.875),
        )
        .child(
            row()
                .center_y()
                .child(query)
                .child(el().size(1.0, 15.0).fill(color(p().fg))),
        );
    let groups = groups(&help.query);
    let empty = groups.is_empty().then(|| {
        text("No shortcuts match")
            .key("help-empty")
            .font(ui(12.5, 400.0))
            .color(color(p().faint))
            .pt(8.0)
    });
    let list = rune::col()
        .key("help-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .scroll_edge_fade(12.0)
        .child(
            rune::col()
                .w_full()
                .gap(12.0)
                .pr(6.0)
                .children(groups.into_iter().map(|(c, rows)| group("help-group", c, rows)))
                .children(empty),
        );
    let panel = rune::col()
        .key("help")
        .w(W)
        .h(H)
        .px(22.0)
        .py(16.0)
        .gap(12.0)
        .radius(10.0)
        .clip_rounded(10.0)
        .fill(color(p().bg))
        .border(1.0, color(p().line))
        .role("dialog")
        .label("Keyboard shortcuts")
        .modal_tx(true, close)
        .child(header)
        .child(field)
        .child(list)
        .child(about(&s.update));
    Some(
        el().key("help-scrim")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(rune::Color::srgb_u8(0, 0, 0).alpha(if p().light { 0.25 } else { 0.45 }))
            .child(panel),
    )
}

/// One category's rows, keyed `{prefix}-{category}`; the settings' Shortcuts section draws them
/// too.
pub(super) fn group(prefix: &str, c: Category, rows: Vec<&'static Entry>) -> El {
    rune::col()
        .key(format!("{prefix}-{}", c.title().to_lowercase().replace(' ', "-")))
        .w_full()
        .child(text(c.title()).font(ui(11.0, 600.0)).color(color(p().faint)).pb(4.0))
        .children(rows.into_iter().map(|e| {
            row()
                .w_full()
                .h(25.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
                .child(
                    text(e.title)
                        .font(ui(12.0, 400.0))
                        .color(color(p().fg))
                        .max_lines(1)
                        .grow(1.0)
                        .shrink(),
                )
                .child(crate::keymap::chord(e).map_or_else(
                    || {
                        text(NO_SHORTCUT)
                            .key(format!(
                                "{prefix}-no-shortcut-{}",
                                e.title.to_lowercase().replace(' ', "-")
                            ))
                            .font(ui(11.0, 400.0))
                            .color(color(p().faint))
                    },
                    |c| shortcut(c.label()),
                ))
        }))
}

/// The version and the update check.
fn about(status: &Status) -> El {
    let ink = match status {
        Status::Available(_) => p().accent,
        Status::Failed => p().warn,
        _ => p().faint,
    };
    let checking = *status == Status::Checking;
    let mut button = row()
        .key("help-check-updates")
        .h(26.0)
        .px(10.0)
        .gap(6.0)
        .radius(6.0)
        .center_y()
        .border(1.0, color(p().line))
        .role("button")
        .label("Check for updates")
        .child(
            icon(&icons::REFRESH_CW, 12.0)
                .color(color(p().dim))
                .icon_stroke_scale(0.875),
        )
        .child(text("Check for updates").font(ui(12.0, 400.0)).color(color(p().dim)));
    if !checking {
        button = button
            .hover(color(p().hover))
            .on_press(crate::chrome::intent(crate::actions::Action::CheckUpdates));
    }
    row()
        .key("help-about")
        .w_full()
        .h(36.0)
        .pt(8.0)
        .gap(8.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
        .child(
            icon(&icons::INFO, 14.0)
                .color(color(p().faint))
                .icon_stroke_scale(0.875),
        )
        .child(text("Lena").font(ui(12.0, 500.0)).color(color(p().dim)))
        .child(text(update::VERSION).font(mono(11.0, 400.0)).color(color(p().faint)))
        .child(el().grow(1.0))
        .child(
            text(status.message())
                .key("help-update-status")
                .font(ui(11.5, 400.0))
                .color(color(ink)),
        )
        .child(button)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::Action;

    #[test]
    fn every_action_is_listed_once_under_its_category() {
        let all = groups("");
        let listed: usize = all.iter().map(|(_, rows)| rows.len()).sum();
        assert_eq!(listed, ACTIONS.len(), "actions without a shortcut too");
        assert_eq!(all[0].0, Category::General, "the general keys come first");
        assert!(all[0].1.iter().any(|e| e.action == Action::Help));
    }

    #[test]
    fn typing_filters_the_list() {
        let found = groups("split");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, Category::Panes);
        assert!(found[0].1.iter().all(|e| e.title.to_lowercase().contains("split")));
        assert!(groups("zzzzqqq").is_empty());
    }
}
