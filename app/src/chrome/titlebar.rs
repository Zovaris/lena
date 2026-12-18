//! What runs in a tab and where, as the chrome names it.

use rune::{El, row, text};

use super::{TOP, keycap, ui};
use crate::State;
use crate::tab::{Tab, tilde};
use crate::theme::{backdrop, color, p};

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
