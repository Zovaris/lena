//! The window chrome. There is no title bar: the terminal starts at the window's top edge. With
//! the sidebar open (the default) the tabs run down the left, grouped by project, with the macOS
//! window buttons in its top strip; with it closed (⌘B) the tabs move up into a row level with
//! the window buttons. The context panel (⌘⇧B, on in the Full layout) sits on the right. The
//! status bar runs along the bottom, unless the settings or ⇧⌘J hide it. The panes fill what
//! they leave. The settings modal opens over all of it.

mod kit;
mod overlay;
mod shell;

pub use kit::{controls, empty, form, icons, layer, list, panel, tokens};
pub use overlay::{hosts_view, hub, passwords_view, settings_view, updates_view};
pub use shell::{agents, caption, context, place, sidebar, statusbar, tabbar, toast, update_banner};

pub(crate) use kit::text::{mono, ui};

use crate::chrome::tokens::{font, radius};
use rune::{Cx, El, Titlebar, el, icon, text};

use crate::State;
use crate::tab::Tab;
use crate::theme::{color, p};
use controls::icon_box;

/// Height of the sidebar's top strip, and of the tab row with the sidebar closed: the window
/// buttons sit in its middle either way, so they never move.
pub const TOP: f32 = 38.0;
/// Height of the status bar.
pub const BOTTOM: f32 = 26.0;
/// Room around the terminal grid; defined with the panes, which lay it out.
pub use crate::panes::{PAD_X, PAD_Y};
/// Width of the sidebar, its right hairline included.
pub const SIDEBAR_W: f32 = 232.0;
/// Where the close button's top-left sits, centring the 14 pt buttons in the top row.
const LIGHTS: (f32, f32) = (14.0, (TOP - 14.0) / 2.0);
/// What the tab row keeps clear at its start for the window buttons.
pub const LIGHTS_W: f32 = 80.0;
/// The interface font; the terminal keeps JetBrains Mono.
pub fn titlebar() -> Titlebar {
    Titlebar::new(TOP).traffic_lights(LIGHTS.0, LIGHTS.1)
}

/// The window buttons show but in Terminal only, where (unless the settings keep them) they
/// wait for the pointer in the top-left corner.
pub fn titlebar_for(s: &State) -> Titlebar {
    let hidden = s.focus && s.settings.hide_window_buttons && !s.lights;
    titlebar().controls(!hidden)
}

/// How long the window buttons stay after the pointer leaves their corner.
pub const LIGHTS_LINGER: std::time::Duration = std::time::Duration::from_millis(400);

/// A chrome region's background (sidebar, tab row, status bar, context panel): `bar`, or, with
/// Translucent chrome on, `bar` at [`CHROME_ALPHA`](crate::theme::CHROME_ALPHA) over the
/// system's behind-window sidebar material, a native blur of the desktop that also follows the
/// window's active state and the system's Reduce transparency setting. The alpha stays high, so
/// the blur tints the chrome without washing out its text. While the window itself is
/// translucent its own blur already lies behind everything, so the chrome adds no second one
/// over it.
pub trait Surface {
    fn surface(self) -> El;
}

impl Surface for El {
    fn surface(self) -> El {
        if crate::theme::translucent() {
            let fill = color(p().bar).alpha(crate::theme::CHROME_ALPHA);
            if crate::theme::opacity() < 1.0 {
                return self.fill(fill);
            }
            self.system_material(rune::SystemMaterial::Sidebar).fill(fill)
        } else {
            self.fill(crate::theme::backdrop(p().bar))
        }
    }
}

/// What Terminal only keeps of the chrome, all of it invisible until used: a strip along the
/// top edge (over the terminal's padding) that moves the window, and the corner where the
/// window buttons wait, which shows them on a small plate while the pointer is there and for
/// [`LIGHTS_LINGER`] after it leaves. The corner moves the window too. macOS resizes the
/// window from its edges as always.
fn terminal_only_grips(s: &State) -> El {
    let plate = s.lights && s.settings.hide_window_buttons;
    let corner = el()
        .key("window-buttons-corner")
        .absolute(0.0, 0.0)
        .w(120.0)
        .h(44.0)
        .window_drag()
        .hover_delays(std::time::Duration::ZERO, LIGHTS_LINGER)
        .on_hover_change(|s: &mut State, inside, _: &mut rune::Tx| s.lights = inside)
        .children(plate.then(|| {
            el().key("window-buttons-plate")
                .absolute(LIGHTS.0 - 8.0, LIGHTS.1 - 7.0)
                .w(68.0)
                .h(26.0)
                .radius(radius::MD)
                .fill(color(p().bar))
                .border(1.0, color(p().line2))
        }));
    el().key("terminal-only")
        .absolute(0.0, 0.0)
        .w_full()
        .h(PAD_Y)
        .child(el().key("window-drag-strip").w_full().h(PAD_Y).window_drag())
        .child(corner)
}

/// The window: the sidebar or the tab row, `body` (the panes), the context panel and the
/// status bar.
pub fn view(s: &State, cx: &mut Cx<State>, body: El) -> El {
    if s.focus {
        return rune::col()
            .key("chrome")
            .w_full()
            .grow(1.0)
            .child(body)
            .child(terminal_only_grips(s));
    }
    let content = if s.sidebar {
        // The title band level with the sidebar's top strip, with the context panel's toggle at
        // its right end, as the tab row has it; the band moves the window.
        let line = if s.captions_shown() { p().line } else { p().bar };
        let band = rune::row()
            .key("title-band")
            .w_full()
            // Its toggles answer in the frame they are pressed, as every panel toggle does.
            .instant_changes()
            .h(TOP)
            .surface()
            .pr(6.0)
            .center_y()
            .border_sides([0.0, 0.0, 1.0, 0.0], color(line))
            .window_drag()
            .child(el().grow(1.0))
            .child(toggle_context(s));
        let below = rune::row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(rune::col().grow(1.0).h_full().child(body))
            .children(context::shown(s).then(|| context::view(s)));
        rune::row()
            .key("content")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(sidebar::view(s, settings_view::covers_sidebar(s, cx.window_width())))
            .child(rune::col().grow(1.0).h_full().child(band).child(below))
    } else {
        rune::row()
            .key("content")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(rune::col().grow(1.0).h_full().child(tabbar::view(s, cx)).child(body))
            .children(context::shown(s).then(|| context::view(s)))
    };
    rune::col()
        .key("chrome")
        .w_full()
        .grow(1.0)
        .child(content)
        .children(s.status_bar_shown().then(|| statusbar::view(s, cx.window_width())))
}

/// Height the status bar takes, none while it is hidden.
pub fn bottom(status_bar: bool) -> f32 {
    if status_bar { BOTTOM } else { 0.0 }
}

/// Width the sidebar takes from the left edge.
pub fn left(sidebar: bool) -> f32 {
    if sidebar { SIDEBAR_W } else { 0.0 }
}

/// What the chrome takes from each side of the window; the panes get the rest.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Insets {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Insets {
    /// No chrome at all: the focus strip aside, the panes take the window.
    pub const NONE: Insets = Insets {
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
    };

    /// The sidebar (else the tab row over the panes), the status bar and the context panel, as
    /// they show.
    pub fn new(sidebar: bool, status_bar: bool, context: bool) -> Insets {
        Insets {
            left: left(sidebar),
            top: TOP,
            right: context::right(context),
            bottom: bottom(status_bar),
        }
    }
}

pub use crate::panes::Tool;

/// Opens the panel for `tool` beside the focused pane, or closes it when the tab shows it.
pub fn on_open_tool(tool: Tool) -> impl Fn(&mut State, &mut rune::Tx) + 'static {
    intent(crate::actions::Action::Tool(tool))
}

/// A press handler that asks the app for `action`, as its shortcut would.
pub fn intent(action: crate::actions::Action) -> impl Fn(&mut State, &mut rune::Tx) + 'static {
    move |s: &mut State, tx: &mut rune::Tx| {
        crate::intent::Intents::act(s, action, tx);
    }
}

/// A press handler that asks the app for `intent`.
pub fn ask(intent: crate::intent::Intent) -> impl Fn(&mut State, &mut rune::Tx) + 'static {
    move |s: &mut State, tx: &mut rune::Tx| {
        crate::intent::Intents::ask(s, intent.clone(), tx);
    }
}

/// The button that opens or closes the sidebar, just right of the window buttons whether the
/// sidebar is `open` or not; lit while it is.
fn toggle_sidebar(open: bool) -> El {
    let label = crate::t!("chrome.toggle-sidebar");
    let button = rune::el()
        .key("toggle-sidebar")
        .w(28.0)
        .h(28.0)
        .radius(radius::MD)
        .center()
        .hover(color(p().hover))
        .no_window_drag()
        .label(label)
        .help(label)
        .child(rune::icon(&icons::SIDEBAR_LEFT, 16.0).color(color(if open {
            crate::theme::chrome().brand
        } else {
            p().faint
        })))
        .on_press(intent(crate::actions::Action::ToggleSidebar));
    if open { button.fill(color(p().raised)) } else { button }
}

/// The button that opens or closes the context panel, at the right end of the title row; lit
/// while the panel shows.
pub fn toggle_context(s: &State) -> El {
    let open = context::shown(s);
    let label = crate::t!("statusbar.context-panel");
    let button = rune::el()
        .key("context-toggle")
        .w(28.0)
        .h(28.0)
        .radius(radius::MD)
        .center()
        .hover(color(p().hover))
        .no_window_drag()
        .label(label)
        .help(label)
        .child(rune::icon(&icons::SIDEBAR_RIGHT, 16.0).color(color(if open {
            crate::theme::chrome().brand
        } else {
            p().faint
        })))
        .on_press(intent(crate::actions::Action::ContextPanel));
    if open { button.fill(color(p().raised)) } else { button }
}

/// What a tab runs, as its icon tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Shell,
    Editor,
    Agent,
    Docker,
    Ssh,
    /// A git panel: the git view, lazygit, a diff or the pull requests.
    Git,
    /// The system monitor or btop.
    System,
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

/// What a pane runs; a tab reads as its focused pane.
pub fn kind(tab: &crate::panes::Pane) -> Kind {
    if let crate::panes::PaneKind::Tool(tool) = tab.kind {
        return match tool {
            Tool::GitView | Tool::Git | Tool::Diff | Tool::PullRequests => Kind::Git,
            Tool::Docker | Tool::Lazydocker => Kind::Docker,
            Tool::System | Tool::Btop => Kind::System,
        };
    }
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

/// The tab's (or a pane's) icon in its box: in the SSH color on a remote host, else `fg` on the
/// active row and `fg3` on the others. Glyphs that fill more of Lucide's grid (sparkles, the
/// container) draw a point smaller so they look the same size as the square ones.
fn kind_icon(tab: &crate::panes::Pane, active: bool) -> El {
    let k = kind(tab);
    let (glyph, size) = match k {
        Kind::Shell => (&icons::SQUARE_TERMINAL, 15.0),
        Kind::Editor => (&icons::FILE_CODE, 15.0),
        Kind::Agent => (&icons::SPARKLES, 14.0),
        Kind::Docker => (&icons::CONTAINER, 14.0),
        Kind::Ssh => (&icons::SERVER, 15.0),
        Kind::Git => (&icons::GIT_BRANCH, 15.0),
        Kind::System => (&icons::GAUGE, 15.0),
    };
    let ink = match k {
        Kind::Ssh => p().ssh,
        _ if active => p().fg,
        _ => p().faint,
    };
    icon_box(icon(glyph, size).color(color(ink)).icon_stroke_scale(0.875))
}

/// The mark for what the tab is doing: an agent waiting (amber), output not yet seen (cyan), or
/// a spinner while a command runs in a shell. Editors and agents run for long, so they spin not.
fn activity_mark(tab: &crate::panes::Pane) -> Option<El> {
    let dot = |c| el().w(7.0).h(7.0).radius(radius::pill(7.0)).fill(color(c));
    let a = tab.activity();
    if a.waiting {
        Some(dot(p().warn).key("waiting"))
    } else if a.unseen_output {
        Some(dot(p().cyan).key("unseen"))
    } else if a.running && kind(tab) == Kind::Shell {
        Some(
            icon(&icons::LOADER_CIRCLE, 13.0)
                .key("spinner")
                .color(color(p().faint))
                .looping(rune::LoopSpec::rotation(1.0)),
        )
    } else {
        None
    }
}

/// The tab's label: what runs in it, as its caption names it; a split tab joins its panes'
/// programs, as `zsh + bun run dev`.
pub(crate) fn label(tab: &Tab) -> String {
    if tab.splits() < 2 {
        return caption::heading(tab.focused()).0;
    }
    let drawer = tab.drawer().map(|(id, _)| id);
    tab.layout
        .all()
        .into_iter()
        .filter(|&id| Some(id) != drawer)
        .filter_map(|id| tab.pane(id))
        .map(|p| caption::heading(p).0)
        .collect::<Vec<_>>()
        .join(" + ")
}

/// How long the pointer rests on a tab before its preview card opens.
const HOVER_DELAY: std::time::Duration = std::time::Duration::from_millis(250);
/// Width of the preview card.
const CARD_W: f32 = 320.0;
/// Rows of the tab's screen the preview card shows.
const CARD_LINES: usize = 4;

/// Makes `el`, tab `i`'s row or top tab, open its preview card once the pointer rests on it,
/// and close it when the pointer leaves.
fn hover_preview(el: El, i: usize) -> El {
    el.hover_delays(HOVER_DELAY, std::time::Duration::ZERO).on_hover_change(
        move |s: &mut State, inside, _: &mut rune::Tx| {
            if inside {
                s.hovered = Some(i);
            } else if s.hovered == Some(i) {
                s.hovered = None;
            }
        },
    )
}

/// The preview card of the tab the pointer rests on: beside its sidebar row, or under its top
/// tab, so it never reaches the window buttons. It shows the tab's label, its folder and
/// branch (or host), what an agent waits for, and the last lines of its screen.
pub fn hover_card(s: &State) -> Option<El> {
    let i = s
        .hovered
        .filter(|&i| i < s.tabs.len() && !s.settings_open() && !s.focus && s.picker().is_none())?;
    let tab = &s.tabs[i];
    let place = &tab.place;
    let a = tab.activity();
    let header = rune::row().gap(8.0).center_y().child(kind_icon(tab, true)).child(
        // The full title, wrapped: a crowded top tab shows only its start.
        text(label(tab))
            .key("hover-card-title")
            .font(ui(font::LABEL, 600.0))
            .color(color(p().fg))
            .max_lines(3)
            .shrink(),
    );
    let at = match &place.ssh {
        Some(host) => Some((host.clone(), p().ssh)),
        None => tab.cwd().map(|cwd| {
            let mut at = crate::tab::tilde(cwd);
            if let Some(git) = &place.git {
                at = format!("{at} · {}", git.branch);
            }
            (at, p().faint)
        }),
    };
    let at = at.map(|(at, ink)| {
        text(at)
            .font(mono(font::CAPTION, 400.0))
            .color(color(ink))
            .truncate_head()
    });
    let waiting = (a.agent.is_some() && (a.waiting || a.reason.is_some())).then(|| {
        let reason = a
            .reason
            .clone()
            .unwrap_or_else(|| crate::t!("context.waiting-for-you").into());
        rune::row()
            .key("hover-card-waiting")
            .gap(6.0)
            .center_y()
            .child(el().w(6.0).h(6.0).radius(radius::pill(6.0)).fill(color(p().warn)))
            .child(
                text(reason)
                    .font(ui(font::CAPTION, 500.0))
                    .color(color(p().warn))
                    .max_lines(2)
                    .shrink(),
            )
    });
    let lines = tab.preview_lines(CARD_LINES);
    let screen = (!lines.is_empty()).then(|| {
        rune::col()
            .key("hover-card-lines")
            .w_full()
            .padding(8.0)
            .radius(radius::MD)
            .fill(color(s.surface()))
            .children(lines.into_iter().map(|line| {
                text(line)
                    .font(mono(font::CAPTION, 400.0))
                    .color(color(p().dim))
                    .max_lines(1)
            }))
    });
    let side = if s.sidebar {
        rune::Side::Right
    } else {
        rune::Side::Bottom
    };
    Some(
        rune::col()
            .key("hover-card")
            .anchored(format!("tab-{i}"), side, rune::Align::Start, 8.0)
            .w(CARD_W)
            .padding(10.0)
            .gap(6.0)
            .radius(radius::MD)
            .fill(color(p().bar))
            .border(1.0, color(p().line))
            .child(header)
            .children(at)
            .children(waiting)
            .children(screen),
    )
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
