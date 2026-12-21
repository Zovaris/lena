//! The tab row while the sidebar is closed: 38 points high like the sidebar's strip, so the
//! macOS window buttons stay put. After the room kept for them, the sidebar's button, then the
//! tabs in the sidebar's order, and at the end buttons for a new tab, the palette and the
//! settings. The whole row moves the window; the tabs and buttons in it keep their presses.
//!
//! Tabs never shrink below [`TAB_MIN`], and an agent's tab keeps a few characters of its title
//! beside its dot and time. When their titles no longer fit, the active tab keeps its whole
//! title (up to [`TAB_MAX`]) and the other tabs share what is left; the active tab shrinks
//! before another tab would lose its title; when they no longer all fit at their least, the row shows the run of tabs that fits around the active one
//! and a compact `+N` button, which lists every tab. Tabs with the same title add their folder,
//! as `claude · api`. A tab's close button shows over the end of its title while the pointer is
//! on it, and closes the tab only once it shows.
//!
//! With more than one group, each run of a group's tabs starts with the group's name (in the SSH
//! color for a host), while there is room for it.

use crate::chrome::Surface;
use crate::chrome::tokens::{font, radius};
use rune::{Cx, El, PopupItem, PopupMenu, Tx, el, icon, row, text};

use crate::State;
use crate::chrome::ask;
use crate::chrome::controls::icon_button;
use crate::chrome::{LIGHTS_W, TOP, activity_mark, hover_preview, icons, kind_icon, label, mono, ui};
use crate::intent::{Intent, Intents};
use crate::tab::TabId;
use crate::theme::{color, p};

const TAB_H: f32 = 26.0;
/// Side of a tab's close button.
const CLOSE: f32 = 18.0;
pub const TAB_MAX: f32 = 200.0;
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

/// About how wide a 13-point UI character is, for measuring a title before layout.
const CHAR_W: f32 = 7.4;

/// Which tabs the bar shows when tabs as wide as `natural` (each at its title's width, in the
/// bar's order), each no narrower than its `mins`, the active one at `active`, share `room`
/// points: the first shown, how many, and each shown tab's width when they do not all fit at
/// their own (`None` lets every tab take its title's width). The active tab keeps its own
/// width, up to [`TAB_MAX`], while the others fit at their least; past that it gives up its
/// width before any other tab drops below its least. The others share the rest, a short title
/// taking no more than it needs. No tab is narrower than [`TAB_MIN`].
pub fn fit(natural: &[f32], mins: &[f32], active: usize, room: f32) -> (usize, usize, Option<Vec<f32>>) {
    let n = natural.len();
    let least = |i: usize| mins.get(i).copied().unwrap_or(0.0).clamp(TAB_MIN, TAB_MAX);
    let own = |i: usize| natural[i].clamp(least(i), TAB_MAX);
    let gaps = |k: usize| k.saturating_sub(1) as f32 * GAP;
    if n == 0 || (0..n).map(own).sum::<f32>() + gaps(n) <= room {
        return (0, n, None);
    }
    let active = active.min(n - 1);
    let others: f32 = (0..n).filter(|&i| i != active).map(least).sum();
    let (first, shown, room, lead) = if least(active) + others + gaps(n) <= room {
        // Every tab fits at its least: the active one takes what the others leave, up to its own.
        let lead = own(active).min(room - others - gaps(n));
        (0, n, room, lead)
    } else {
        // The overflow button and its margins.
        let room = room - OVERFLOW_W - 8.0 - GAP;
        let lead = own(active).min(room).max(least(active).min(room.max(0.0)));
        // The run around the active tab, reaching back first so the active one ends it.
        let (mut first, mut last, mut used) = (active, active, lead);
        loop {
            if first > 0 && used + GAP + least(first - 1) <= room {
                first -= 1;
                used += GAP + least(first);
            } else if last + 1 < n && used + GAP + least(last + 1) <= room {
                last += 1;
                used += GAP + least(last);
            } else {
                break;
            }
        }
        (first, last + 1 - first, room, lead)
    };
    let rest: Vec<usize> = (first..first + shown).filter(|&i| i != active).collect();
    let mut widths = vec![0.0; n];
    widths[active] = lead;
    // Each takes its least, then the room left over goes to them evenly, a tab whose title is
    // short taking no more than it needs.
    let mut left = (room - lead - gaps(shown) - rest.iter().map(|&i| least(i)).sum::<f32>()).max(0.0);
    let mut by_size = rest;
    by_size.sort_by(|&a, &b| (own(a) - least(a)).total_cmp(&(own(b) - least(b))));
    let mut count = by_size.len();
    for i in by_size {
        let more = (own(i) - least(i)).min(left / count as f32);
        widths[i] = least(i) + more;
        left -= more;
        count -= 1;
    }
    (first, shown, Some(widths[first..first + shown].to_vec()))
}

/// Characters of a title a crowded tab still shows beside an agent's marks.
const TITLE_MIN_CHARS: f32 = 6.0;

/// The room tab `i` needs around its title: its padding, icon and gap, and its activity mark
/// or an agent's dot and time.
fn chrome_width(s: &State, i: usize) -> f32 {
    let tab = &s.tabs[i];
    let marks = if crate::chrome::agents::run_of(tab).is_some() {
        7.0 + 16.0 + 7.0 + 4.0 * 7.0
    } else if activity_mark(tab).is_some() {
        7.0 + 16.0
    } else {
        0.0
    };
    20.0 + 14.0 + 7.0 + marks
}

/// About how wide tab `i` is at its own width, titled `title`.
fn natural_width(s: &State, i: usize, title: &str) -> f32 {
    chrome_width(s, i) + title.chars().count() as f32 * CHAR_W
}

/// The narrowest tab `i` gets: its marks and a few characters of its title, so an agent's
/// tab never shows its time with no name.
fn least_width(s: &State, i: usize) -> f32 {
    chrome_width(s, i) + TITLE_MIN_CHARS * CHAR_W
}

/// Each tab's title, by index: its label, and when another tab has the same label, its
/// folder after it when that tells them apart, as `claude · api`.
pub fn titles(s: &State) -> Vec<String> {
    let labels: Vec<String> = s.tabs.iter().map(label).collect();
    let folder = |i: usize| {
        crate::chrome::place::of(&s.tabs[i])
            .cwd
            .as_ref()
            .and_then(|c| c.file_name())
            .map(|f| f.to_string_lossy().into_owned())
    };
    labels
        .iter()
        .enumerate()
        .map(|(i, l)| {
            // Only when the folder tells the twins apart.
            let own = folder(i);
            let twin = labels
                .iter()
                .enumerate()
                .any(|(j, m)| j != i && m == l && folder(j) != own);
            match own.filter(|_| twin) {
                Some(f) if f != *l => format!("{l} · {f}"),
                _ => l.clone(),
            }
        })
        .collect()
}

/// The list of every tab, the active one checked; picking one makes it active.
fn open_list(s: &mut State, tx: &mut Tx) {
    let key = |id: TabId| format!("{id:?}");
    let titles = titles(s);
    let items = s
        .order()
        .into_iter()
        .map(|i| PopupItem::new(key(s.tabs[i].id), titles[i].clone()).checked(i == s.active));
    let menu = PopupMenu::new().items(items);
    tx.popup_menu(menu, "tab-overflow", move |s: &mut State, picked, tx| {
        if let Some(i) = picked.and_then(|id| s.tabs.iter().position(|t| key(t.id) == id)) {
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
    let titles = titles(s);
    let natural: Vec<f32> = order.iter().map(|&i| natural_width(s, i, &titles[i])).collect();
    let mins: Vec<f32> = order.iter().map(|&i| least_width(s, i)).collect();
    // The groups' names while every tab fits beside them.
    let named = labelled && fit(&natural, &mins, active, base - groups as f32 * (LABEL_W + GAP)).1 == order.len();
    let labels = if named { groups as f32 * (LABEL_W + GAP) } else { 0.0 };
    let (first, shown, widths) = fit(&natural, &mins, active, base - labels);
    let hidden = order.len() - shown;
    let mut last_group = None;
    let mut items: Vec<El> = Vec::with_capacity(shown + groups);
    for (k, i) in order.into_iter().skip(first).take(shown).enumerate() {
        let group = s.tabs[i].group.id;
        if named && last_group != Some(group) {
            items.push(group_label(s, group, last_group.is_none()));
        }
        last_group = Some(group);
        let width = widths.as_ref().map(|w| w[k]);
        items.push(top_tab(s, i, titles[i].clone(), width));
    }
    let overflow = (hidden > 0).then(|| {
        el().key("tab-overflow")
            .w(OVERFLOW_W)
            .h(22.0)
            .mx(4.0)
            .radius(radius::MD)
            .center()
            .fill(color(p().hover))
            .border(1.0, color(p().line2))
            .no_window_drag()
            .label(crate::tn!("tabbar.more-tabs", hidden))
            .help(crate::t!("tabbar.all-tabs"))
            .on_press(open_list)
            .child(
                text(format!("+{hidden}"))
                    .font(mono(font::LABEL, 400.0))
                    .color(color(p().dim)),
            )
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
        .child(
            text(name)
                .font(ui(font::LABEL, 600.0))
                .color(color(ink))
                .max_lines(1)
                .shrink(),
        )
}

/// Tab `i` in the row, titled `title`, `width` wide while the tabs are crowded.
fn top_tab(s: &State, i: usize, title: String, width: Option<f32>) -> El {
    let tab = &s.tabs[i];
    let active = i == s.active;
    let close = el()
        .key(format!("close-{i}"))
        .w(CLOSE)
        .h(CLOSE)
        .radius(radius::SM)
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
        .radius(radius::SM)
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
        .min_w(least_width(s, i).clamp(TAB_MIN, TAB_MAX))
        .max_w(TAB_MAX)
        .shrink()
        .px(10.0)
        .gap(7.0)
        .radius(radius::MD)
        .center_y()
        .hover_group()
        .no_window_drag()
        .label(title.clone())
        .on_press(ask(Intent::SelectTab(i)))
        .child(kind_icon(tab, active))
        .child(
            text(title.clone())
                .font(ui(font::BODY, if active { 500.0 } else { 400.0 }))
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
        tab_el = tab_el.w(w).min_w(w);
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
            .font(mono(font::CAPTION, 400.0))
            .color(color(agents::ink(run)))
            .max_lines(1),
    )
}
