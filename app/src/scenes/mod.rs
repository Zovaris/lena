//! The snapshot scenes: each sets up the state the way `cargo xtask snapshot` draws it.

mod chrome;
mod docker;
mod git;
mod groups;
mod hosts;
mod panes;
mod scripts;
mod statusbar;
mod system;

pub use chrome::*;
pub use docker::*;
pub use git::*;
pub use groups::*;
pub use hosts::*;
pub use panes::*;
pub use scripts::*;
pub use statusbar::*;
pub use system::*;

use crate::picker::Picker;
use crate::probe::Place;
use crate::selection::{Selection, Unit};
use crate::tab::Tab;
use crate::{SIZE, State, grid_size, passwords, settings, theme, update};

/// A scene's name and how it sets up the state.
pub type Scene = (&'static str, fn(&mut State));

/// Commands the snapshot scenes run instead of the login shell.
pub const SCENES: &[Scene] = &[
    ("basics", |s| scene(s, BASICS)),
    ("vim", |s| {
        scene(s, "exec vim -u NONE -n -c 'syntax on' xtask/scenes/fixture.txt")
    }),
    ("selection", |s| {
        scene(s, BASICS);
        s.tabs[0].selection = Some(Selection {
            anchor: (5, 0),
            head: (40, 2),
            unit: Unit::Cell,
        });
    }),
    ("btop", |s| scene(s, "exec btop")),
    ("lazygit", |s| scene(s, LAZYGIT)),
    ("zellij", |s| scene(s, ZELLIJ)),
    ("keyboard", |s| scene(s, KEYBOARD)),
    ("attributes", |s| scene(s, ATTRIBUTES)),
    ("links", |s| {
        scene(s, LINKS);
        s.tabs[0].pointer = Some((8, 0));
    }),
    ("chrome", chrome_scene),
    ("sidebar-hidden", |s| {
        chrome_scene(s);
        s.sidebar = false;
    }),
    ("tabs-overflow", tabs_overflow_scene),
    ("ssh", ssh_scene),
    ("terminal-only", |s| {
        chrome_scene(s);
        s.focus = true;
    }),
    ("terminal-only-hover", |s| {
        chrome_scene(s);
        s.focus = true;
        s.lights = true;
    }),
    ("groups-home", groups_home_scene),
    ("status-settings", settings_scene),
    ("status-default", default_scene),
    ("status-minimal", minimal_scene),
    ("status-all", all_scene),
    ("hover", hover_scene),
    ("settings", |s| {
        chrome_scene(s);
        s.modal = true;
    }),
    ("settings-appearance", |s| {
        chrome_scene(s);
        s.modal = true;
        s.section = crate::chrome::settings_view::Section::Appearance;
    }),
    ("settings-general", |s| {
        chrome_scene(s);
        s.modal = true;
        s.section = crate::chrome::settings_view::Section::General;
    }),
    ("settings-appearance-end", |s| {
        chrome_scene(s);
        s.modal = true;
        s.section = crate::chrome::settings_view::Section::Appearance;
        scrolled_to_end();
    }),
    ("settings-appearance-end-light", |s| {
        chrome_scene(s);
        s.settings.appearance = theme::Appearance::Light;
        s.modal = true;
        s.section = crate::chrome::settings_view::Section::Appearance;
        scrolled_to_end();
    }),
    // Ayu's orange must stay in the terminal: the settings' controls keep the chrome's blue.
    ("settings-appearance-ayu", |s| {
        chrome_scene(s);
        s.settings.theme = theme::Theme::Ayu;
        s.settings.appearance = theme::Appearance::Light;
        s.modal = true;
        s.section = crate::chrome::settings_view::Section::Appearance;
    }),
    ("settings-appearance-light", |s| {
        chrome_scene(s);
        s.settings.appearance = theme::Appearance::Light;
        s.modal = true;
        s.section = crate::chrome::settings_view::Section::Appearance;
    }),
    ("full", |s| {
        chrome_scene(s);
        s.settings.layout = settings::Layout::Full;
        s.settings.context_panel = true;
        s.settings.show_ip = false;
    }),
    ("context", context_scene),
    ("pull-request", pull_request_scene),
    ("translucent", |s| {
        chrome_scene(s);
        s.settings.opacity = 0.93;
    }),
    ("light", |s| {
        chrome_scene(s);
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("light-rose-pine", |s| {
        chrome_scene(s);
        s.settings.theme = theme::Theme::RosePine;
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("light-ayu", |s| {
        chrome_scene(s);
        s.settings.theme = theme::Theme::Ayu;
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("scrollback", |s| scene(s, SCROLLBACK)),
    ("flood", |s| scene(s, "seq -f '%.0f' 1 1000000; exec cat")),
    ("flood-cat", |s| scene(s, FLOOD_CAT)),
    ("split", split_scene),
    ("system-a", strip_scene),
    ("system-b", rail_scene),
    ("ports", ports_scene),
    ("quick-select", |s| scene(s, QUICK)),
    ("blocks", |s| {
        scene(s, BLOCKS);
        s.tabs[0].block = Some(0);
    }),
    ("help", |s| {
        chrome_scene(s);
        s.help = Some(crate::chrome::help::Help::default());
        s.update = update::Status::NoReleases;
    }),
    ("git-a", |s| git_scene(s, "git-a")),
    ("git-a-split", |s| git_scene(s, "git-a-split")),
    ("git-b", |s| git_scene(s, "git-b")),
    ("git-prs", |s| git_scene(s, "git-prs")),
    ("git-clean", |s| git_scene(s, "git-clean")),
    ("git-norepo", |s| git_scene(s, "git-norepo")),
    ("git-nogit", |s| git_scene(s, "git-nogit")),
    ("git-nogh", |s| git_scene(s, "git-nogh")),
    ("docker", |s| docker_scene(s, crate::docker::sample())),
    ("docker-missing", |s| {
        docker_scene(s, crate::docker::state(crate::docker::Engine::Missing))
    }),
    ("docker-stopped", |s| {
        let engine = crate::docker::Engine::Stopped {
            runtime: Some(crate::docker::Runtime::OrbStack),
            host: "unix:///Users/me/.orbstack/run/docker.sock".into(),
        };
        docker_scene(s, crate::docker::state(engine));
    }),
    ("docker-empty", |s| {
        let engine = crate::docker::Engine::Ready {
            context: "orbstack".into(),
        };
        docker_scene(s, crate::docker::state(engine));
    }),
    ("groups", groups_scene),
    ("hosts", hosts_scene),
    ("hosts-light", |s| {
        hosts_scene(s);
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("hosts-settings", |s| hosts_settings(s, false)),
    ("hosts-settings-light", |s| {
        hosts_settings(s, false);
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("hosts-settings-all", |s| hosts_settings(s, true)),
    ("passwords", |s| {
        chrome_scene(s);
        s.vault = passwords::sample();
        s.modal = true;
        s.section = crate::chrome::settings_view::Section::Passwords;
    }),
    ("password-prompt", |s| {
        scene(s, SUDO);
        s.vault = passwords::sample();
    }),
    ("palette", |s| {
        scene(s, PROMPT);
        s.picker = Some(Picker::palette());
        if let Some(p) = &mut s.picker {
            p.type_text("split");
        }
    }),
    // The same chrome in Spanish, to catch text that runs longer than the English it replaces.
    ("es-hosts", |s| {
        hosts_scene(s);
        spanish(s);
    }),
    ("es-hosts-settings", |s| {
        hosts_settings(s, false);
        spanish(s);
    }),
    ("es-hosts-settings-light", |s| {
        hosts_settings(s, false);
        s.settings.appearance = theme::Appearance::Light;
        spanish(s);
    }),
    ("toasts", toasts_scene),
    ("toasts-light", |s| {
        toasts_scene(s);
        s.settings.appearance = theme::Appearance::Light;
    }),
    // The toasts' text is made when they are pushed, so the language comes first.
    ("es-toasts", |s| {
        spanish(s);
        toasts_scene(s);
    }),
    ("es-chrome", |s| {
        chrome_scene(s);
        spanish(s);
    }),
    ("es-full", |s| {
        chrome_scene(s);
        s.settings.layout = settings::Layout::Full;
        s.settings.context_panel = true;
        s.settings.show_ip = false;
        spanish(s);
    }),
    ("es-settings", |s| {
        chrome_scene(s);
        s.modal = true;
        spanish(s);
    }),
    ("es-settings-appearance", |s| {
        chrome_scene(s);
        s.modal = true;
        s.section = crate::chrome::settings_view::Section::Appearance;
        spanish(s);
    }),
    ("es-settings-appearance-end", |s| {
        chrome_scene(s);
        s.modal = true;
        s.section = crate::chrome::settings_view::Section::Appearance;
        scrolled_to_end();
        spanish(s);
    }),
    ("es-settings-general", |s| {
        chrome_scene(s);
        s.modal = true;
        s.section = crate::chrome::settings_view::Section::General;
        spanish(s);
    }),
    ("es-status-settings", |s| {
        settings_scene(s);
        spanish(s);
    }),
    ("es-help", |s| {
        chrome_scene(s);
        s.help = Some(crate::chrome::help::Help::default());
        s.update = update::Status::NoReleases;
        spanish(s);
    }),
    ("git-es", |s| {
        git_scene(s, "git-a");
        spanish(s);
    }),
    ("es-system", |s| {
        strip_scene(s);
        spanish(s);
    }),
    ("agents", agents_scene),
    ("agents-light", |s| {
        agents_scene(s);
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("es-agents", |s| {
        agents_scene(s);
        spanish(s);
    }),
    ("agents-context", agents_context_scene),
    ("agents-minimal", agents_minimal_scene),
    ("es-palette", |s| {
        scene(s, PROMPT);
        spanish(s);
        s.picker = Some(Picker::palette());
        if let Some(p) = &mut s.picker {
            p.type_text("div");
        }
    }),
];

/// Opens the settings page scrolled to its end.
fn scrolled_to_end() {
    crate::chrome::settings_view::SCROLL_END.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Shows the chrome in Spanish.
fn spanish(s: &mut State) {
    s.settings.language = crate::i18n::Language::Es;
    crate::i18n::set(crate::i18n::Language::Es);
}

/// One tab running `script`, with no probe so the bars show the same on every machine.
pub fn scene(s: &mut State, script: &str) {
    s.tabs[0].argv = sh(script);
    s.probing = false;
}

pub fn sh(script: &str) -> Vec<String> {
    vec!["/bin/sh".into(), "-c".into(), script.into()]
}

pub fn fixed(argv: Vec<String>, place: Place) -> Tab {
    let mut tab = Tab::new(argv, None, grid_size(SIZE, true));
    tab.place = place;
    tab
}
