//! The tab row while the sidebar is closed: 38 points high like the sidebar's strip, so the
//! macOS window buttons stay put. After the room kept for them, the sidebar's button, then the
//! tabs in the sidebar's order, and at the end buttons for a new tab, the palette and the
//! settings. The whole row moves the window; the tabs and buttons in it keep their presses.
//!
//! Tabs never shrink below [`TAB_MIN`]. When they no longer all fit, the row shows the run of
//! tabs that fits around the active one and a compact `+N` button, which lists every tab. A
//! tab's close button shows over the end of its title while the pointer is on it, and closes
//! the tab only once it shows.
//!
//! With more than one group, each run of a group's tabs starts with the group's name (in the SSH
//! color for a host), while there is room for it.

use crate::chrome::Surface;
use rune::{Cx, El, PopupItem, PopupMenu, Tx, el, icon, row, text};

use crate::State;
use crate::chrome::ask;
use crate::chrome::controls::icon_button;
use crate::chrome::{LIGHTS_W, TOP, activity_mark, hover_preview, icons, kind_icon, label, mono, ui};
use crate::intent::{Intent, Intents};
use crate::theme::{color, p};

const TAB_H: f32 = 26.0;
/// Side of a tab's close button.
const CLOSE: f32 = 18.0;
const TAB_MAX: f32 = 200.0;
/// The narrowest a tab gets: its icon and a few characters of its title.
pub const TAB_MIN: f32 = 100.0;
/// How long the pointer rests on an inactive tab's hidden close button before it counts as shown.
const SHOWN: std::time::Duration = std::time::Duration::from_millis(100);
/// Space between the bar's children.
const GAP: f32 = 2.0;
/// Width of the button that lists the tabs that do not fit.
const OVERFLOW_W: f32 = 40.0;
/// The most a group's name takes before its run of tabs, its 12-point lead included.
const LABEL_W: f32 = 84.0;
/// What the row keeps before the tabs (the window buttons and the sidebar's button) and after
/// them (new tab, palette, settings, the context panel's button and the right padding).
const BEFORE_TABS: f32 = LIGHTS_W + 28.0 + GAP + 4.0;
const AFTER_TABS: f32 = 28.0 * 4.0 + GAP * 6.0 + 6.0 + 8.0;

/// Which tabs the bar shows when `n` tabs, the active one at `active` in the bar's order,
/// share `room` points: the first shown and how many, and a fixed width for each when they
/// do not all fit (`None` lets every tab take its title's width, down to [`TAB_MIN`]).
pub fn fit(n: usize, active: usize, room: f32) -> (usize, usize, Option<f32>) {
    let needs = |k: usize| k as f32 * TAB_MIN + k.saturating_sub(1) as f32 * GAP;
    if n == 0 || needs(n) <= room {
        return (0, n, None);
    }
    // The overflow button and its margins.
    let room = room - OVERFLOW_W - 8.0 - GAP;
    let shown = (((room + GAP) / (TAB_MIN + GAP)).floor() as usize).clamp(1, n);
    let first = active.saturating_sub(shown - 1).min(n - shown);
    let width = ((room - (shown - 1) as f32 * GAP) / shown as f32).clamp(TAB_MIN, TAB_MAX);
    (first, shown, Some(width))
}

/// The list of every tab, the active one checked; picking one makes it active.
fn open_list(s: &mut State, tx: &mut Tx) {
    let items = s.order().into_iter().map(|i| {
        let title = label(&s.tabs[i]);
        PopupItem::new(i.to_string(), title).checked(i == s.active)
    });
    let menu = PopupMenu::new().items(items);
    tx.popup_menu(menu, "tab-overflow", |s: &mut State, picked, tx| {
        if let Some(i) = picked.and_then(|id| id.parse::<usize>().ok()) {
            s.ask(Intent::SelectTab(i), tx);
        }
    });
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let order = s.order();
    let active = order.iter().position(|&i| i == s.active).unwrap_or(0);
    let groups = if s.settings.group_tabs {
        s.groups.arrange(&s.tabs).len()
    } else {
        0
    };
    let labelled = groups > 1;
    let base = cx.window_size().0 - BEFORE_TABS - AFTER_TABS;
    // The groups' names while every tab fits beside them.
    let named = labelled && fit(order.len(), active, base - groups as f32 * (LABEL_W + GAP)).1 == order.len();
    let labels = if named { groups as f32 * (LABEL_W + GAP) } else { 0.0 };
    let (first, shown, width) = fit(order.len(), active, base - labels);
    let hidden = order.len() - shown;
    let mut last_group = None;
    let mut items: Vec<El> = Vec::with_capacity(shown + groups);
    for i in order.into_iter().skip(first).take(shown) {
        let group = s.tabs[i].group.id;
        if named && last_group != Some(group) {
            items.push(group_label(s, group, last_group.is_none()));
        }
        last_group = Some(group);
        items.push(top_tab(s, i, width));
    }
    let overflow = (hidden > 0).then(|| {
        el().key("tab-overflow")
            .w(OVERFLOW_W)
            .h(22.0)
            .mx(4.0)
            .radius(6.0)
            .center()
            .fill(color(p().hover))
            .border(1.0, color(p().line2))
            .no_window_drag()
            .label(crate::tn!("tabbar.more-tabs", hidden))
            .help(crate::t!("tabbar.all-tabs"))
            .on_press(open_list)
            .child(text(format!("+{hidden}")).font(mono(12.0, 400.0)).color(color(p().dim)))
    });
    let new_tab = icon_button("new-tab", crate::t!("tabbar.new-tab"), &icons::PLUS)
        .on_press(crate::chrome::intent(crate::actions::Action::NewTab));
    let palette = icon_button("palette", crate::t!("chrome.command-palette"), &icons::SEARCH)
        .on_press(crate::chrome::intent(crate::actions::Action::Palette));
    let settings = icon_button("settings", crate::t!("chrome.settings"), &icons::SETTINGS)
        .on_press(crate::chrome::intent(crate::actions::Action::Settings));
    row()
        .key("tabbar")
        .w_full()
        .h(TOP)
        .surface()
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .window_drag()
        .center_y()
        .pl(LIGHTS_W)
        .pr(6.0)
        .gap(GAP)
        .child(crate::chrome::toggle_sidebar(false))
        .child(el().w(4.0))
        .children(items)
        .children(overflow)
        .child(el().grow(1.0))
        .child(new_tab)
        .child(palette)
        .child(settings)
        .child(crate::chrome::toggle_context(s))
}

/// A group's name before its run of top tabs, in the SSH color for a host's group.
fn group_label(s: &State, id: crate::groups::GroupId, first: bool) -> El {
    let group = s.groups.get(id);
    let name = group.map_or_else(
        || crate::t!("chrome.group-other").to_string(),
        |g| g.shown_name().to_string(),
    );
    let ink = match group.and_then(|g| g.origin.as_ref()) {
        Some(crate::groups::Origin::Host(_)) => p().ssh,
        _ => p().faint,
    };
    row()
        .key(format!("tab-group-{id}"))
        .max_w(LABEL_W)
        .h(TAB_H)
        .pl(if first { 4.0 } else { 12.0 })
        .pr(6.0)
        .center_y()
        .label(name.clone())
        .child(text(name).font(ui(12.0, 600.0)).color(color(ink)).max_lines(1).shrink())
}

/// Tab `i` in the row, `width` wide while the tabs are crowded.
fn top_tab(s: &State, i: usize, width: Option<f32>) -> El {
    let tab = &s.tabs[i];
    let active = i == s.active;
    let title = label(tab);
    let close = el()
        .key(format!("close-{i}"))
        .w(CLOSE)
        .h(CLOSE)
        .radius(4.0)
        .center()
        .hover(color(p().line2))
        .label(crate::t!("chrome.close-named", name = title))
        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
            // The button is hidden until the pointer is on it; a press it never showed for
            // picks the tab instead.
            let intent = if s.over_close == Some(i) {
                Intent::CloseTab(i)
            } else {
                Intent::SelectTab(i)
            };
            s.ask(intent, tx);
        })
        .child(icon(&icons::X, 11.0).color(color(p().dim)));
    // No close button at rest: it shows over the end of the title while the pointer is on the
    // tab, so the titles keep that space.
    let under = if active { p().raised } else { p().hover };
    let close = el()
        .absolute_frac(1.0, 0.0)
        .offset(-(CLOSE + 4.0), (TAB_H - CLOSE) / 2.0)
        .radius(4.0)
        .fill(color(under))
        .group_opacity(0.0, 1.0)
        // It takes presses once it has faded in, not on the press that reveals it.
        .hover_delays(SHOWN, std::time::Duration::ZERO)
        .on_hover_change(move |s: &mut State, inside, _: &mut rune::Tx| {
            if inside {
                s.over_close = Some(i);
            } else if s.over_close == Some(i) {
                s.over_close = None;
            }
        })
        .child(close);
    let mut tab_el = row()
        .key(format!("tab-{i}"))
        .h(TAB_H)
        .min_w(TAB_MIN)
        .max_w(TAB_MAX)
        .shrink()
        .px(10.0)
        .gap(7.0)
        .radius(6.0)
        .center_y()
        .hover_group()
        .no_window_drag()
        .label(title.clone())
        .on_press(ask(Intent::SelectTab(i)))
        .child(kind_icon(tab, active))
        .child(
            text(title.clone())
                .font(ui(13.0, if active { 500.0 } else { 400.0 }))
                .color(color(if active { p().fg } else { p().dim }))
                .max_lines(1)
                .shrink(),
        )
        .children(agent_note(tab, i))
        .children(match crate::chrome::agents::run_of(tab) {
            Some(run) => crate::chrome::agents::mark(run, format!("agent-mark-{i}")),
            None => activity_mark(tab),
        })
        .child(close);
    let waiting = crate::chrome::agents::run_of(tab).is_some_and(|r| r.state == crate::activity::AgentState::Waiting);
    if let Some(w) = width {
        tab_el = tab_el.w(w);
    }
    // Crowded tabs cut their titles short; the preview card carries the full one, so the
    // tab adds no tooltip that would repeat it.
    tab_el = hover_preview(tab_el, i);
    if waiting {
        tab_el.fill(color(p().attn_bg))
    } else if active {
        tab_el.fill(color(p().raised))
    } else {
        tab_el.hover(color(p().hover))
    }
}

/// An agent tab's time after its title, in mono: how long it has worked or waited (amber, on
/// the amber tab), the exit status of a failure; a finished run says it with its dot alone.
fn agent_note(tab: &crate::tab::Tab, i: usize) -> Option<El> {
    use crate::activity::AgentState;
    use crate::chrome::agents;
    let run = agents::run_of(tab)?;
    let note = match run.state {
        AgentState::Failed(code) => crate::t!("agents.exit", code = code),
        _ => agents::time_text(run, std::time::Instant::now())?,
    };
    Some(
        text(note)
            .key(format!("agent-note-{i}"))
            .font(mono(11.5, 400.0))
            .color(color(agents::ink(run)))
            .max_lines(1),
    )
}
