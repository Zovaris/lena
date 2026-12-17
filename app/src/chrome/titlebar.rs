//! The title bar over the terminal while the sidebar is open: what runs in the active tab and
//! where, then buttons to close the sidebar, search and open the settings. It moves the window.

use rune::{El, el, row, text};

use super::{TOP, icon_button, icons, keycap, on_open_settings, ui};
use crate::State;
use crate::tab::{Tab, tilde};
use crate::theme::{backdrop, color, p};

pub fn view(s: &State) -> El {
    let tab = &s.tabs[s.active];
    let (program, place) = heading(tab);
    let place = place.map(|p| {
        text(format!("· {p}"))
            .font(ui(12.0, 400.0))
            .color(color(crate::theme::p().faint))
            .max_lines(1)
            .elide_head()
            .shrink()
    });
    row()
        .key("titlebar")
        .w_full()
        .h(TOP)
        .fill(backdrop(p().bar))
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .window_drag()
        .center_y()
        .pl(14.0)
        .pr(8.0)
        .gap(6.0)
        .child(text(program).font(ui(12.0, 500.0)).color(color(p().dim)).max_lines(1))
        .children(place)
        .child(el().grow(1.0))
        .child(buttons(true))
}

/// The only chrome in focus mode: what runs and where, centred over the terminal in the
/// terminal's own background, with the shortcut that leaves. It moves the window, and keeps the
/// top row's height so the window buttons stay where they were.
pub fn focus_strip(s: &State) -> El {
    let (program, place) = heading(&s.tabs[s.active]);
    let line = match place {
        Some(place) => format!("{program} · {place}"),
        None => program,
    };
    row()
        .key("focus-strip")
        .w_full()
        .h(TOP)
        .fill(backdrop(s.surface()))
        .window_drag()
        .center()
        .gap(8.0)
        .child(text(line).font(ui(12.0, 400.0)).color(color(p().faint)).max_lines(1))
        .child(keycap("⌘."))
}

/// The buttons at the end of the top row: the sidebar toggle, search (with the sidebar open)
/// and the settings.
pub fn buttons(search: bool) -> El {
    let toggle = icon_button("toggle-sidebar", "Toggle sidebar (⌘B)", &icons::PANEL_LEFT)
        .on_press(|s: &mut State| s.sidebar = !s.sidebar);
    let find = search.then(|| {
        icon_button("search", "Find (⌘F)", &icons::SEARCH)
            .on_press(|s: &mut State| crate::find::open(&mut s.tabs[s.active]))
    });
    let settings = icon_button("settings", "Settings", &icons::SETTINGS).on_press(on_open_settings);
    row().gap(2.0).center_y().child(toggle).children(find).child(settings)
}

/// The program in front (the shell's name when nothing else runs) and where: the SSH host, or
/// the folder.
fn heading(tab: &Tab) -> (String, Option<String>) {
    let place = &tab.place;
    let program = place.program.clone().unwrap_or_else(shell);
    let at = match &place.ssh {
        Some(host) => Some(host.clone()),
        None => place.cwd.as_deref().or(tab.start_in.as_deref()).map(tilde),
    };
    (program, at)
}

/// The login shell's name.
fn shell() -> String {
    std::env::var("SHELL")
        .ok()
        .and_then(|s| s.rsplit('/').next().map(str::to_string))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "shell".into())
}
