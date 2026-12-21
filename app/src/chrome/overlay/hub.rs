//! The hub: a modal the size of the settings with four pages down the left. Projects (⌘O) lists
//! recent folders to open in a new tab or a split; Help (⌘/) explains getting started, shell
//! integration and custom shortcuts and links the docs; Shortcuts lists every keyboard shortcut,
//! read from the actions table so it never disagrees with the keys or the palette; Updates is
//! the updater of Settings ▸ General. Typing filters the page, ↑↓ pick a project, Tab and ⇧Tab
//! change page, Escape clears the search and then closes.

use crate::chrome::tokens::{font, radius};
use rune::{El, Icon, Key, KeyEvent, Tx, el, icon, row, text};

use crate::State;
use crate::actions::{ACTIONS, Action, Category, Entry, category};
use crate::app::Overlay;
use crate::chrome::controls::keycap;
use crate::chrome::{icons, mono, ui};
use crate::fuzzy;
use crate::theme::{color, p};
use crate::update;

#[path = "hub_help.rs"]
mod help_page;
#[path = "hub_projects.rs"]
pub mod projects_page;

const NAV_W: f32 = 200.0;

/// A page of the hub.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Projects,
    Help,
    Shortcuts,
    Updates,
}

impl Page {
    pub const ALL: [Page; 4] = [Page::Projects, Page::Help, Page::Shortcuts, Page::Updates];

    fn label(self) -> &'static str {
        match self {
            Page::Projects => crate::t!("hub.projects"),
            Page::Help => crate::t!("hub.help"),
            Page::Shortcuts => crate::t!("hub.shortcuts"),
            Page::Updates => crate::t!("hub.updates"),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Page::Projects => "projects",
            Page::Help => "help",
            Page::Shortcuts => "shortcuts",
            Page::Updates => "updates",
        }
    }

    fn icon(self) -> &'static Icon {
        match self {
            Page::Projects => &icons::FOLDER,
            Page::Help => &icons::INFO,
            Page::Shortcuts => &icons::KEYBOARD,
            Page::Updates => &icons::ARROW_DOWN,
        }
    }

    /// The action that opens the page, for its keycap.
    fn action(self) -> Option<Action> {
        match self {
            Page::Projects => Some(Action::RecentProjects),
            Page::Help => Some(Action::Help),
            Page::Shortcuts | Page::Updates => None,
        }
    }

    /// What the search field says while empty; `None` for a page without one.
    fn search(self) -> Option<&'static str> {
        match self {
            Page::Projects => Some(crate::t!("hub.projects.search")),
            Page::Help => Some(crate::t!("hub.help.search")),
            Page::Shortcuts => Some(crate::t!("hub.shortcuts.search")),
            Page::Updates => None,
        }
    }

    fn step(self, by: isize) -> Page {
        let i = Page::ALL.iter().position(|&x| x == self).unwrap_or(0) as isize;
        Page::ALL[(i + by).rem_euclid(Page::ALL.len() as isize) as usize]
    }
}

/// The open hub.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hub {
    pub page: Page,
    pub query: String,
    /// The picked row of the Projects page.
    pub selected: usize,
}

/// The shortcuts matching `query` (actions only the palette runs have none), grouped in [`Category::ALL`]'s order; empty groups are
/// left out.
pub fn groups(query: &str) -> Vec<(Category, Vec<&'static Entry>)> {
    let hits = fuzzy::filter(query, ACTIONS, |e| e.name());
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

/// Opens the hub at `page`, shows `page` when it is open at another, or closes it when it
/// already shows `page`.
pub fn toggle(s: &mut State, page: Page) {
    match s.hub() {
        Some(h) if h.page == page => s.close_overlay(),
        _ => show(s, page),
    }
}

/// Opens the hub at `page`, or switches to it.
pub fn show(s: &mut State, page: Page) {
    if page == Page::Projects {
        s.projects.ask_zoxide();
    }
    s.open(Overlay::Hub(Hub { page, ..Hub::default() }));
}

fn close(s: &mut State, tx: &mut Tx) {
    tx.instant();
    s.close_hub();
    tx.blur();
}

/// A key while the hub is open; every key stays in it.
pub fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match crate::actions::of(ev) {
        Some(Action::Help) => {
            toggle(s, Page::Help);
            return true;
        }
        Some(Action::RecentProjects) => {
            toggle(s, Page::Projects);
            return true;
        }
        _ => {}
    }
    let Some(hub) = s.hub_mut() else { return false };
    let page = hub.page;
    match &ev.key {
        Key::Escape if !hub.query.is_empty() => {
            hub.query.clear();
            hub.selected = 0;
        }
        Key::Escape => close(s, tx),
        Key::Tab => show(s, page.step(if ev.mods.shift { -1 } else { 1 })),
        Key::Up if page == Page::Projects => hub.selected = hub.selected.saturating_sub(1),
        Key::Down if page == Page::Projects => {
            let n = projects_page::items(s).len();
            if let Some(hub) = s.hub_mut() {
                hub.selected = (hub.selected + 1).min(n.saturating_sub(1));
            }
        }
        Key::Enter if page == Page::Projects => {
            let picked = projects_page::items(s).into_iter().nth(hub_selected(s));
            if let Some(project) = picked {
                projects_page::open(s, project.path, ev.mods.cmd, tx);
            }
        }
        Key::Backspace if page.search().is_some() => {
            if ev.mods.cmd || ev.mods.alt {
                hub.query.clear();
            } else {
                hub.query.pop();
            }
            hub.selected = 0;
        }
        Key::Text(t) if page.search().is_some() && !ev.mods.ctrl && !ev.mods.cmd => {
            hub.query.extend(t.chars().filter(|c| !c.is_control()));
            hub.selected = 0;
        }
        _ => {}
    }
    true
}

fn hub_selected(s: &State) -> usize {
    s.hub().map_or(0, |h| h.selected)
}

/// Text typed through the input method, into the search field.
pub fn type_text(s: &mut State, text: &str) {
    if let Some(hub) = s.hub_mut()
        && hub.page.search().is_some()
    {
        hub.query.extend(text.chars().filter(|c| !c.is_control()));
        hub.selected = 0;
    }
}

/// The hub over a dimmed window, while it is open.
pub fn view(s: &State) -> Option<El> {
    let hub = s.hub()?;
    let mut content = rune::col()
        .key("hub-content")
        .w(0.0)
        .grow(1.0)
        .h_full()
        .px(26.0)
        .pt(20.0)
        .pb(18.0)
        .gap(14.0);
    if let Some(hint) = hub.page.search() {
        content = content.child(search_field(&hub.query, hint));
    } else {
        content = content.child(
            text(hub.page.label())
                .font(ui(font::TITLE, 600.0))
                .color(color(p().fg))
                .h(32.0),
        );
    }
    let body = match hub.page {
        Page::Projects => projects_page::view(s, hub),
        Page::Help => help_page::view(s, &hub.query),
        Page::Shortcuts => shortcuts(&hub.query),
        Page::Updates => crate::chrome::updates_view::body(s),
    };
    content = content.child(
        rune::col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec::default())
            .scroll_edge_fade(12.0)
            .child(body.key(format!("hub-page-{}", hub.page.key()))),
    );
    let panel = row()
        .key("hub")
        .w(crate::chrome::settings_view::W)
        .h(crate::chrome::settings_view::H)
        .max_w_frac(1.0)
        .max_h_frac(1.0)
        .radius(radius::LG)
        .clip_rounded(12.0)
        .fill(color(p().bg))
        .role("dialog")
        .label(hub.page.label())
        .modal_tx(true, close)
        .child(nav(s, hub.page))
        .child(content);
    Some(
        crate::chrome::layer::scrim("hub-scrim")
            .center()
            .pt(crate::chrome::TOP + 6.0)
            .pb(24.0)
            .px(24.0)
            .child(crate::chrome::layer::panel(panel)),
    )
}

/// The pages down the left, and the version at the bottom.
fn nav(s: &State, on: Page) -> El {
    let items = Page::ALL.into_iter().map(|page| {
        let here = page == on;
        let mut item = row()
            .key(format!("hub-nav-{}", page.key()))
            .h(32.0)
            .px(10.0)
            .gap(10.0)
            .radius(radius::MD)
            .center_y()
            .role("tab")
            .label(page.label())
            .a11y_selected(here)
            .on_press(move |s: &mut State, _: &mut Tx| show(s, page))
            .child(
                icon(page.icon(), 15.0)
                    .color(color(if here { p().fg } else { p().faint }))
                    .icon_stroke_scale(0.875),
            )
            .child(
                text(page.label())
                    .font(ui(font::BODY, if here { 500.0 } else { 400.0 }))
                    .color(color(if here { p().fg } else { p().dim }))
                    .grow(1.0),
            );
        if let Some(chord) = page
            .action()
            .and_then(|a| ACTIONS.iter().find(|e| e.action == a))
            .and_then(crate::keymap::chord)
        {
            item = item.child(keycap(chord.label()));
        }
        if page == Page::Updates && matches!(s.updater.status, update::Status::Available(_)) {
            item = item.child(
                el().key("hub-update-dot")
                    .size(6.0, 6.0)
                    .radius(radius::SM)
                    .fill(color(crate::theme::chrome().brand)),
            );
        }
        if here {
            item.fill(color(p().raised))
        } else {
            item.hover(color(p().hover))
        }
    });
    rune::col()
        .key("hub-nav")
        .w(NAV_W)
        .h_full()
        .px(10.0)
        .pt(16.0)
        .pb(16.0)
        .gap(2.0)
        .fill(color(p().bar))
        .border_sides([0.0, 1.0, 0.0, 0.0], color(p().line))
        .children(items)
        .child(el().grow(1.0))
        .child(
            text(format!("Lena {}", update::VERSION)) // i18n: verbatim
                .key("hub-version")
                .font(mono(font::CAPTION, 400.0))
                .color(color(p().faint))
                .px(10.0),
        )
}

/// The search field, focused while the hub is open: its ring shows where typing goes.
fn search_field(query: &str, hint: &'static str) -> El {
    let shown = if query.is_empty() {
        text(hint).font(ui(font::BODY, 400.0)).color(color(p().faint))
    } else {
        text(query.to_string()).font(ui(font::BODY, 400.0)).color(color(p().fg))
    };
    row()
        .key("hub-query")
        .w_full()
        .h(34.0)
        .px(10.0)
        .gap(8.0)
        .radius(radius::MD)
        .center_y()
        .fill(color(p().raised))
        .border(1.0, color(crate::theme::chrome().brand))
        .role("searchbox")
        .label(hint)
        .child(
            icon(&icons::SEARCH, 14.0)
                .color(color(p().faint))
                .icon_stroke_scale(0.875),
        )
        .child(
            row()
                .center_y()
                .grow(1.0)
                .child(shown)
                .child(el().size(1.0, 15.0).fill(color(p().fg))),
        )
}

/// The Shortcuts page: every action by category, filtered by `query`.
fn shortcuts(query: &str) -> El {
    let groups = groups(query);
    let empty = groups
        .is_empty()
        .then(|| empty_line("hub-shortcuts-empty", crate::t!("hub.shortcuts.none")));
    rune::col()
        .w_full()
        .gap(14.0)
        .pr(6.0)
        .children(groups.into_iter().map(|(c, rows)| group("hub-group", c, rows)))
        .children(empty)
}

/// A line that says a page has nothing to show.
pub(super) fn empty_line(key: &'static str, what: &str) -> El {
    text(what.to_string())
        .key(key)
        .wrap()
        .w_full()
        .font(ui(font::LABEL, 400.0))
        .color(color(p().faint))
        .pt(8.0)
}

/// One shortcut: its name and its keycap, or "no shortcut".
pub(super) fn shortcut_row(prefix: &str, e: &'static Entry) -> El {
    row()
        .w_full()
        .h(25.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .child(
            text(e.name())
                .font(ui(font::LABEL, 400.0))
                .color(color(p().fg))
                .max_lines(1)
                .grow(1.0)
                .shrink(),
        )
        .child(crate::keymap::chord(e).map_or_else(
            || {
                text(crate::t!("help.no-shortcut"))
                    .key(format!("{prefix}-no-shortcut-{}", e.id.replace('_', "-")))
                    .font(ui(font::CAPTION, 400.0))
                    .color(color(p().faint))
            },
            |c| keycap(c.label()),
        ))
}

/// One category's rows, keyed `{prefix}-{category}`; the settings' Shortcuts section draws them
/// too.
pub(super) fn group(prefix: &str, c: Category, rows: Vec<&'static Entry>) -> El {
    rune::col()
        .key(format!("{prefix}-{}", c.key()))
        .w_full()
        .child(
            text(c.title())
                .font(ui(font::CAPTION, 600.0))
                .color(color(p().faint))
                .pb(4.0),
        )
        .children(rows.into_iter().map(|e| shortcut_row(prefix, e)))
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn tab_walks_the_pages_round() {
        assert_eq!(Page::Projects.step(1), Page::Help);
        assert_eq!(Page::Updates.step(1), Page::Projects);
        assert_eq!(Page::Projects.step(-1), Page::Updates);
    }
}
