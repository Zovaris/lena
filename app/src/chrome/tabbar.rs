//! The tab bar while the sidebar is closed: the tabs beside the macOS window buttons, in the
//! sidebar's order, then a button for a new one, and the top row's buttons at the end. The
//! whole bar moves the window; the tabs and buttons in it keep their presses.
//!
//! Tabs never shrink below [`TAB_MIN`]. When they no longer all fit, the bar shows the run of
//! tabs that fits around the active one and a compact button counting the rest, which opens a
//! list of every tab. Only the active tab keeps room for its close button; the others show it
//! over the end of their title while the pointer is on them, and it closes the tab only once
//! it shows.
//!
//! With more than one group, each run of a group's tabs starts with the group's name, small,
//! after a short rule.

use rune::{Cx, El, PopupItem, PopupMenu, Tx, el, icon, row, text};

use super::{AFTER_LIGHTS, TOP, activity_mark, hover_preview, icons, kind_icon, label, titlebar, ui};
use crate::State;
use crate::theme::{backdrop, color, p};

const TAB_H: f32 = 28.0;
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
const OVERFLOW_W: f32 = 44.0;
/// What the bar keeps for everything after the tabs: the new-tab button, the top row's two
/// buttons, the gaps between them and the right padding.
/// The most a group's name takes before its run of tabs.
const LABEL_W: f32 = 72.0;
/// Width of a group's rule alone, when the tabs leave no room for its name.
const RULE_W: f32 = 8.0;
const AFTER_TABS: f32 = 24.0 + 26.0 * 2.0 + GAP * 5.0 + 8.0;

/// Which tabs the bar shows when `n` tabs, the active one at `active` in the bar's order,
/// share `room` points: the first shown and how many, and a fixed width for each when they
/// do not all fit (`None` lets every tab take its title's width, down to [`TAB_MIN`]).
pub fn fit(n: usize, active: usize, room: f32) -> (usize, usize, Option<f32>) {
    let needs = |k: usize| k as f32 * TAB_MIN + k.saturating_sub(1) as f32 * GAP;
    if n == 0 || needs(n) <= room {
        return (0, n, None);
    }
    let room = room - OVERFLOW_W - GAP;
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
    tx.popup_menu(menu, "tab-overflow", |s: &mut State, picked, _| {
        if let Some(i) = picked.and_then(|id| id.parse::<usize>().ok())
            && i < s.tabs.len()
        {
            s.active = i;
        }
    });
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let leading = cx.chrome_insets().leading + AFTER_LIGHTS;
    let surface = s.surface();
    let order = s.order();
    let active = order.iter().position(|&i| i == s.active).unwrap_or(0);
    let groups = if s.settings.group_tabs {
        s.groups.arrange(&s.tabs).len()
    } else {
        0
    };
    let labelled = groups > 1;
    let base = cx.window_size().0 - leading - AFTER_TABS;
    // The groups' names while every tab fits beside them, else only their rules.
    let named = labelled && fit(order.len(), active, base - groups as f32 * (LABEL_W + GAP)).1 == order.len();
    let labels = match (labelled, named) {
        (false, _) => 0.0,
        (true, true) => groups as f32 * (LABEL_W + GAP),
        (true, false) => (groups - 1) as f32 * (RULE_W + GAP),
    };
    let (first, shown, width) = fit(order.len(), active, base - labels);
    let hidden = order.len() - shown;
    let mut last_group = None;
    let mut items: Vec<El> = Vec::with_capacity(shown + groups);
    for i in order.into_iter().skip(first).take(shown) {
        let group = s.tabs[i].group.id;
        // Every run but the first starts with its group's rule; the first with its name too.
        if labelled && last_group != Some(group) && (named || last_group.is_some()) {
            items.push(group_label(s, group, named));
        }
        last_group = Some(group);
        items.push(top_tab(s, i, width, surface));
    }
    let overflow = (hidden > 0).then(|| {
        row()
            .key("tab-overflow")
            .w(OVERFLOW_W)
            .h(24.0)
            .radius(6.0)
            .center()
            .gap(2.0)
            .hover(color(p().hover))
            .no_window_drag()
            .label(format!("{hidden} more tabs"))
            .help("All tabs")
            .on_press(open_list)
            .child(text(format!("+{hidden}")).font(ui(11.0, 500.0)).color(color(p().dim)))
            .child(icon(&icons::CHEVRON_DOWN, 12.0).color(color(p().faint)))
    });
    let new_tab = el()
        .key("new-tab")
        .w(24.0)
        .h(24.0)
        .radius(6.0)
        .center()
        .hover(color(p().hover))
        .no_window_drag()
        .label("New tab")
        .help("New tab (⌘T)")
        .on_press(|s: &mut State| s.open_tab())
        .child(icon(&icons::PLUS, 13.0).color(color(p().faint)));
    row()
        .key("tabbar")
        .w_full()
        .h(TOP)
        .fill(backdrop(p().bar))
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .window_drag()
        .center_y()
        .pl(leading)
        .pr(8.0)
        .gap(GAP)
        .children(items)
        .children(overflow)
        .child(new_tab)
        .child(el().grow(1.0))
        .child(titlebar::buttons(false))
}

/// A group's rule and name (only the rule unless `named`) before its run of top tabs, in the
/// SSH color for a host's group.
fn group_label(s: &State, id: crate::groups::GroupId, named: bool) -> El {
    let group = s.groups.get(id);
    let name = group.map_or_else(|| "Other".to_string(), |g| g.name.clone());
    let ink = match group.and_then(|g| g.origin.as_ref()) {
        Some(crate::groups::Origin::Host(_)) => p().ssh,
        _ => p().faint,
    };
    row()
        .key(format!("tab-group-{id}"))
        .max_w(LABEL_W)
        .h(TAB_H)
        .pl(4.0)
        .gap(6.0)
        .center_y()
        .label(name.clone())
        .child(el().w(2.0).h(12.0).radius(1.0).fill(color(ink)))
        .children(named.then(|| text(name).font(ui(10.5, 600.0)).color(color(ink)).max_lines(1).shrink()))
}

/// Tab `i` in the bar, `width` wide while the tabs are crowded.
fn top_tab(s: &State, i: usize, width: Option<f32>, surface: crate::theme::Rgb) -> El {
    let tab = &s.tabs[i];
    let active = i == s.active;
    let title = label(tab);
    let close = el()
        .key(format!("close-{i}"))
        .w(CLOSE)
        .h(CLOSE)
        .radius(4.0)
        .center()
        .hover(color(p().line))
        .label(format!("Close {title}"))
        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
            // An inactive tab's button is hidden until the pointer is on it; a press it
            // never showed for picks the tab instead.
            if active || s.over_close == Some(i) {
                s.close_or_quit(i, tx);
            } else {
                s.active = i;
            }
        })
        .child(icon(&icons::X, 11.0).color(color(p().dim)));
    // Only the active tab keeps room for its close button; on the others it shows over the
    // end of the title while the pointer is on the tab, so the titles get that space.
    let close = if active {
        close
    } else {
        el().absolute_frac(1.0, 0.0)
            .offset(-(CLOSE + 4.0), (TAB_H - CLOSE) / 2.0)
            .radius(4.0)
            .fill(backdrop(p().bar))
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
            .child(close.fill(color(p().hover)))
    };
    let mut tab_el = row()
        .key(format!("tab-{i}"))
        .h(TAB_H)
        .min_w(TAB_MIN)
        .max_w(TAB_MAX)
        .shrink()
        .pl(10.0)
        .pr(if active { 4.0 } else { 10.0 })
        .gap(7.0)
        .radius(7.0)
        .center_y()
        .hover_group()
        .no_window_drag()
        .label(title.clone())
        .on_press(move |s: &mut State| s.active = i)
        .child(kind_icon(tab, 12.0, active))
        .child(
            text(title.clone())
                .font(ui(12.0, if active { 500.0 } else { 400.0 }))
                .color(color(if active { p().fg } else { p().dim }))
                .max_lines(1)
                .shrink(),
        )
        .children(activity_mark(tab))
        .child(close);
    if let Some(w) = width {
        tab_el = tab_el.w(w);
    }
    // Crowded tabs cut their titles short; the preview card carries the full one, so the
    // tab adds no tooltip that would repeat it.
    tab_el = hover_preview(tab_el, i);
    tab_el = if active {
        tab_el.fill(backdrop(surface))
    } else {
        tab_el.hover(color(p().hover))
    };
    tab_el
}
