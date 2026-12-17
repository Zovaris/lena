//! The window chrome. With the sidebar open (the default) the tabs run down the left, grouped by
//! project, with the macOS window buttons in its top strip, and a title bar sits over the
//! terminal; with it closed (⌘B) the tabs move up beside the window buttons. The status bar runs
//! along the bottom in both, unless the settings hide it. The terminal grid fills what they
//! leave. The settings modal opens over all of it.

pub mod icons;
pub mod settings;
pub mod sidebar;
pub mod statusbar;
pub mod tabbar;
pub mod titlebar;

use rune::{Cx, El, Family, Icon, TextStyle, Titlebar, el, icon, text};

use crate::State;
use crate::tab::Tab;
use crate::theme::{color, p};

/// Height of the top row: the title bar, or the tab bar with the sidebar closed.
pub const TOP: f32 = 38.0;
/// Height of the status bar.
pub const BOTTOM: f32 = 26.0;
/// Room left around the terminal grid.
pub const PAD: f32 = 6.0;
/// Width of the sidebar, its right hairline included.
pub const SIDEBAR_W: f32 = 232.0;
/// Where the close button's top-left sits, centring the 14 pt buttons in the top row.
const LIGHTS: (f32, f32) = (14.0, (TOP - 14.0) / 2.0);
/// Space kept clear after the zoom button before the first tab.
const AFTER_LIGHTS: f32 = 12.0;
/// The interface font; the terminal keeps JetBrains Mono.
const UI_FAMILY: &str = "System Font, .SF NS, Helvetica Neue";

pub fn titlebar() -> Titlebar {
    Titlebar::new(TOP).traffic_lights(LIGHTS.0, LIGHTS.1)
}

/// The window: sidebar or top tabs, the title bar, `body` (the terminal) and the status bar.
pub fn view(s: &State, cx: &mut Cx<State>, body: El) -> El {
    let main = if s.sidebar {
        rune::col().grow(1.0).h_full().child(titlebar::view(s)).child(body)
    } else {
        rune::col().grow(1.0).h_full().child(tabbar::view(s, cx)).child(body)
    };
    let content = rune::row()
        .key("content")
        .w_full()
        .grow(1.0)
        .children(s.sidebar.then(|| sidebar::view(s)))
        .child(main);
    rune::col()
        .key("chrome")
        .w_full()
        .grow(1.0)
        .child(content)
        .children(s.settings.status_bar.then(|| statusbar::view(s)))
}

/// Height the status bar takes, none while it is hidden.
pub fn bottom(status_bar: bool) -> f32 {
    if status_bar { BOTTOM } else { 0.0 }
}

/// Where the terminal grid starts: right of the sidebar while it is open, under the top row.
pub fn grid_origin(sidebar: bool) -> (f32, f32) {
    (left(sidebar) + PAD, TOP + PAD)
}

/// Width the sidebar takes from the left edge.
pub fn left(sidebar: bool) -> f32 {
    if sidebar { SIDEBAR_W } else { 0.0 }
}

pub use crate::panes::Tool;

/// Opens the panel for `tool` beside the focused pane, or closes it when the tab shows it.
pub fn on_open_tool(s: &mut State, tool: Tool) {
    s.open_tool(tool, crate::panes::Split::Right);
}

/// Opens the settings at the section last shown.
pub fn on_open_settings(s: &mut State) {
    s.modal = true;
}

fn ui(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).family(Family::Named(UI_FAMILY))
}

fn mono(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).family(Family::Mono)
}

/// A square button holding an icon.
fn icon_button(key: &'static str, label: &'static str, glyph: &'static Icon) -> El {
    el().key(key)
        .w(26.0)
        .h(26.0)
        .radius(6.0)
        .center()
        .hover(color(p().hover))
        .no_window_drag()
        .label(label)
        .help(label)
        .child(icon(glyph, 15.0).color(color(p().faint)).icon_stroke_scale(0.875))
}

/// What a tab runs, as its icon tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Shell,
    Editor,
    Agent,
    Docker,
    Ssh,
}

const EDITORS: &[&str] = &["vim", "nvim", "vi", "hx", "helix", "nano", "emacs", "micro", "kak"];
const AGENTS: &[&str] = &[
    "claude",
    "codex",
    "aider",
    "gemini",
    "opencode",
    "amp",
    "goose",
    "cursor-agent",
];
const DOCKER: &[&str] = &["docker", "docker-compose", "lazydocker", "podman", "ctop"];

pub fn kind(tab: &Tab) -> Kind {
    if tab.place.ssh.is_some() {
        return Kind::Ssh;
    }
    if tab.activity().agent.is_some() {
        return Kind::Agent;
    }
    match tab.place.program.as_deref() {
        Some(p) if EDITORS.contains(&p) => Kind::Editor,
        Some(p) if AGENTS.contains(&p) => Kind::Agent,
        Some(p) if DOCKER.contains(&p) => Kind::Docker,
        _ => Kind::Shell,
    }
}

/// The tab's icon, in the SSH color on a remote host.
fn kind_icon(tab: &Tab, size: f32, active: bool) -> El {
    let k = kind(tab);
    let glyph = match k {
        Kind::Shell => &icons::SQUARE_TERMINAL,
        Kind::Editor => &icons::FILE_CODE,
        Kind::Agent => &icons::SPARKLES,
        Kind::Docker => &icons::CONTAINER,
        Kind::Ssh => &icons::SERVER,
    };
    let ink = match k {
        Kind::Ssh => p().ssh,
        _ if active => p().dim,
        _ => p().faint,
    };
    icon(glyph, size).color(color(ink)).icon_stroke_scale(0.875)
}

/// The mark for what the tab is doing: an agent waiting (amber), output not yet seen (cyan), or
/// a spinner while a command runs in a shell. Editors and agents run for long, so they spin not.
fn activity_mark(tab: &Tab) -> Option<El> {
    let dot = |c| el().w(6.0).h(6.0).radius(3.0).fill(color(c));
    let a = tab.activity();
    if a.waiting {
        Some(dot(p().warn).key("waiting"))
    } else if a.unseen_output {
        Some(dot(p().cyan).key("unseen"))
    } else if a.running && kind(tab) == Kind::Shell {
        Some(
            icon(&icons::LOADER_CIRCLE, 11.0)
                .key("spinner")
                .color(color(p().faint))
                .looping(rune::LoopSpec::rotation(1.0)),
        )
    } else {
        None
    }
}

/// The tab's label: an agent with its task as "claude · Fix login", else the tab's title.
fn label(tab: &Tab) -> String {
    match &tab.activity().agent {
        Some(agent) => match &agent.title {
            Some(task) => format!("{} · {task}", agent.name),
            None => agent.name.clone(),
        },
        None => tab.title(),
    }
}

/// The last lines of the tab's screen, shown when the pointer rests on it.
fn preview(tab: &Tab) -> Option<String> {
    let lines = tab.preview_lines(4);
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// A keyboard shortcut drawn as a small keycap.
fn keycap(keys: &'static str) -> El {
    el().px(4.0)
        .radius(4.0)
        .border(1.0, color(p().line))
        .child(text(keys).font(mono(10.0, 400.0)).color(color(p().faint)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::Place;

    #[test]
    fn programs_pick_the_icon() {
        let mut tab = Tab::new(Vec::new(), None, (10, 2));
        let with = |tab: &mut Tab, program: &str, ssh: Option<&str>| {
            tab.place = Place {
                program: Some(program.into()),
                ssh: ssh.map(Into::into),
                ..Place::default()
            };
            kind(tab)
        };
        assert_eq!(kind(&tab), Kind::Shell);
        assert_eq!(with(&mut tab, "nvim", None), Kind::Editor);
        assert_eq!(with(&mut tab, "claude", None), Kind::Agent);
        assert_eq!(with(&mut tab, "lazydocker", None), Kind::Docker);
        assert_eq!(with(&mut tab, "ssh", Some("web-1")), Kind::Ssh);
        assert_eq!(with(&mut tab, "cargo", None), Kind::Shell);
    }
}
