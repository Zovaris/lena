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
    ("status-empty", |s| {
        // Every part off: the bar gives its height to the terminal.
        chrome_scene(s);
        for item in crate::settings::Item::ALL {
            s.settings.status_items.set(item, false);
        }
    }),
    ("hover", hover_scene),
    ("settings", |s| {
        chrome_scene(s);
        s.overlay = crate::app::Overlay::Settings;
    }),
    ("settings-appearance", |s| {
        chrome_scene(s);
        s.overlay = crate::app::Overlay::Settings;
        s.section = crate::chrome::settings_view::Section::Appearance;
    }),
    ("settings-general", |s| {
        chrome_scene(s);
        s.overlay = crate::app::Overlay::Settings;
        s.section = crate::chrome::settings_view::Section::General;
    }),
    ("settings-appearance-end", |s| {
        chrome_scene(s);
        s.overlay = crate::app::Overlay::Settings;
        s.section = crate::chrome::settings_view::Section::Appearance;
        scrolled_to_end();
    }),
    ("settings-appearance-end-light", |s| {
        chrome_scene(s);
        s.settings.appearance = theme::Appearance::Light;
        s.overlay = crate::app::Overlay::Settings;
        s.section = crate::chrome::settings_view::Section::Appearance;
        scrolled_to_end();
    }),
    // Ayu's orange must stay in the terminal: the settings' controls keep the chrome's blue.
    ("settings-appearance-ayu", |s| {
        chrome_scene(s);
        s.settings.theme = theme::Theme::Ayu;
        s.settings.appearance = theme::Appearance::Light;
        s.overlay = crate::app::Overlay::Settings;
        s.section = crate::chrome::settings_view::Section::Appearance;
    }),
    ("settings-appearance-light", |s| {
        chrome_scene(s);
        s.settings.appearance = theme::Appearance::Light;
        s.overlay = crate::app::Overlay::Settings;
        s.section = crate::chrome::settings_view::Section::Appearance;
    }),
    ("settings-fonts", fonts_scene),
    ("settings-fonts-light", |s| {
        fonts_scene(s);
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("full", |s| {
        chrome_scene(s);
        s.settings.layout = settings::Layout::Full;
        s.settings.context_panel = true;
        s.settings.show_ip = false;
    }),
    ("context", context_scene),
    ("pull-request", pull_request_scene),
    ("tailscale-missing", |s| {
        // Without Tailscale the Network section keeps the local address and counts no peers,
        // and the status bar has no Tailscale address.
        context_scene(s);
        s.system.network.tailscale = None;
        s.hosts.tailnet = None;
    }),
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
    ("search", |s| scene(s, SCROLLBACK)),
    ("search-light", |s| {
        scene(s, SCROLLBACK);
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("flood", |s| scene(s, "seq -f '%.0f' 1 1000000; exec cat")),
    ("flood-cat", |s| scene(s, FLOOD_CAT)),
    ("split", split_scene),
    ("system-a", strip_scene),
    ("system-b", rail_scene),
    ("ports", ports_scene),
    ("quick-select", |s| scene(s, QUICK)),
    ("quick-select-log", |s| scene(s, QUICK_LOG)),
    ("blocks", |s| {
        scene(s, BLOCKS);
        s.tabs[0].block = Some(0);
    }),
    ("help", |s| hub_scene(s, crate::chrome::hub::Page::Help)),
    ("hub-projects", |s| hub_scene(s, crate::chrome::hub::Page::Projects)),
    ("hub-projects-light", |s| {
        hub_scene(s, crate::chrome::hub::Page::Projects);
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("hub-shortcuts", |s| hub_scene(s, crate::chrome::hub::Page::Shortcuts)),
    ("git-a", |s| git_scene(s, "git-a")),
    ("git-a-split", |s| git_scene(s, "git-a-split")),
    ("git-b", |s| git_scene(s, "git-b")),
    ("git-prs", |s| git_scene(s, "git-prs")),
    ("git-clean", |s| git_scene(s, "git-clean")),
    ("git-norepo", |s| git_scene(s, "git-norepo")),
    ("git-nogit", |s| git_scene(s, "git-nogit")),
    ("git-nogh", |s| git_scene(s, "git-nogh")),
    ("git-loading", |s| git_scene(s, "git-loading")),
    // The git view in half a window, one column at a time.
    ("split-git", |s| split_git_scene(s, "git-a", false)),
    ("split-git-light", |s| {
        split_git_scene(s, "git-a", false);
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("split-git-diff", |s| split_git_scene(s, "git-a", true)),
    ("split-git-stream", |s| split_git_scene(s, "git-b", false)),
    ("split-git-prs", |s| split_git_scene(s, "git-prs", true)),
    ("es-split-git", |s| {
        spanish(s);
        split_git_scene(s, "git-a", false);
    }),
    ("es-split-git-diff", |s| {
        spanish(s);
        split_git_scene(s, "git-a", true);
    }),
    // Lines longer than the diff is wide: wrapped, unified, side by side and in the stream.
    ("git-long", |s| git_scene(s, "git-long")),
    ("git-long-light", |s| {
        git_scene(s, "git-long");
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("git-long-split", |s| git_scene(s, "git-long-split")),
    ("git-long-split-light", |s| {
        git_scene(s, "git-long-split");
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("split-git-long", |s| split_git_scene(s, "git-long", true)),
    ("split-git-long-light", |s| {
        split_git_scene(s, "git-long", true);
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("split-git-long-stream", |s| split_git_scene(s, "git-long-stream", true)),
    ("es-split-git-long", |s| {
        spanish(s);
        split_git_scene(s, "git-long", true);
    }),
    // A pane too narrow for the caption's whole pull request part, with each state of its checks.
    ("narrow-git", |s| narrow_git_scene(s, crate::pr::Checks::Pending)),
    ("narrow-git-light", |s| {
        narrow_git_scene(s, crate::pr::Checks::Failing);
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("es-narrow-git", |s| {
        spanish(s);
        narrow_git_scene(s, crate::pr::Checks::Passing);
    }),
    ("git-keys", |s| {
        // The keys card over the view, the view dimmed behind it.
        git_scene(s, "git-a");
        if let Some(git) = s.tabs[s.active].focused_mut().git.as_mut() {
            git.help = true;
        }
    }),
    ("docker", |s| docker_scene(s, crate::docker::sample())),
    ("docker-missing", |s| {
        docker_scene(s, crate::docker::state(crate::docker::Engine::Missing))
    }),
    ("docker-missing-chosen", |s| {
        let mut d = crate::docker::state(crate::docker::Engine::Missing);
        d.choice = Some(crate::docker::Runtime::OrbStack);
        docker_scene(s, d);
    }),
    ("docker-missing-nobrew", |s| {
        let mut d = crate::docker::state(crate::docker::Engine::Missing);
        d.choice = Some(crate::docker::Runtime::OrbStack);
        d.brew = None;
        docker_scene(s, d);
    }),
    ("docker-stopped", |s| {
        let engine = crate::docker::Engine::Stopped {
            runtime: Some(crate::docker::Runtime::OrbStack),
            host: "unix:///Users/me/.orbstack/run/docker.sock".into(),
        };
        docker_scene(s, crate::docker::state(engine));
    }),
    ("docker-checking", |s| docker_scene(s, crate::docker::Docker::default())),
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
        s.overlay = crate::app::Overlay::Settings;
        s.section = crate::chrome::settings_view::Section::Passwords;
    }),
    ("password-prompt", |s| {
        scene(s, SUDO);
        s.vault = passwords::sample();
    }),
    ("palette", |s| {
        scene(s, PROMPT);
        s.overlay = crate::app::Overlay::Picker(Picker::palette());
        if let Some(p) = s.picker_mut() {
            p.type_text("split");
        }
    }),
    // The same chrome in Spanish, to catch text that runs longer than the English it replaces. The
    // language comes first, as in the app, since some text (toasts, host facts, the date) is made
    // when its data is.
    ("es-hosts", |s| {
        spanish(s);
        hosts_scene(s);
    }),
    ("es-hosts-settings", |s| {
        spanish(s);
        hosts_settings(s, false);
    }),
    ("es-hosts-settings-light", |s| {
        spanish(s);
        hosts_settings(s, false);
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("toasts", toasts_scene),
    ("toasts-light", |s| {
        toasts_scene(s);
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("es-toasts", |s| {
        spanish(s);
        toasts_scene(s);
    }),
    ("es-chrome", |s| {
        spanish(s);
        chrome_scene(s);
    }),
    ("es-full", |s| {
        spanish(s);
        chrome_scene(s);
        s.settings.layout = settings::Layout::Full;
        s.settings.context_panel = true;
        s.settings.show_ip = false;
    }),
    ("es-settings", |s| {
        spanish(s);
        chrome_scene(s);
        s.overlay = crate::app::Overlay::Settings;
    }),
    ("es-settings-appearance", |s| {
        spanish(s);
        chrome_scene(s);
        s.overlay = crate::app::Overlay::Settings;
        s.section = crate::chrome::settings_view::Section::Appearance;
    }),
    ("es-settings-appearance-end", |s| {
        spanish(s);
        chrome_scene(s);
        s.overlay = crate::app::Overlay::Settings;
        s.section = crate::chrome::settings_view::Section::Appearance;
        scrolled_to_end();
    }),
    ("es-settings-fonts", |s| {
        spanish(s);
        fonts_scene(s);
        s.fonts.query = rune::TextEdit::new("mo");
    }),
    ("es-settings-general", |s| {
        spanish(s);
        chrome_scene(s);
        s.overlay = crate::app::Overlay::Settings;
        s.section = crate::chrome::settings_view::Section::General;
    }),
    ("es-status-settings", |s| {
        spanish(s);
        settings_scene(s);
    }),
    ("es-help", |s| {
        spanish(s);
        hub_scene(s, crate::chrome::hub::Page::Help);
    }),
    ("es-hub-projects", |s| {
        spanish(s);
        hub_scene(s, crate::chrome::hub::Page::Projects);
    }),
    ("git-es", |s| {
        spanish(s);
        git_scene(s, "git-a");
    }),
    ("es-system", |s| {
        spanish(s);
        strip_scene(s);
    }),
    ("agents", agents_scene),
    ("agents-light", |s| {
        agents_scene(s);
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("es-agents", |s| {
        spanish(s);
        agents_scene(s);
    }),
    ("agents-context", agents_context_scene),
    ("agents-minimal", agents_minimal_scene),
    ("update-checked", |s| {
        updates_scene(s, update::Status::UpToDate);
        s.updater.checked = Some(1_000_000);
    }),
    ("update-available", |s| {
        updates_scene(s, update::Status::Available(sample_release()))
    }),
    ("update-available-light", |s| {
        updates_scene(s, update::Status::Available(sample_release()));
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("es-update-available", |s| {
        spanish(s);
        updates_scene(s, update::Status::Available(sample_release()));
    }),
    ("update-installing", |s| {
        updates_scene(
            s,
            update::Status::Installing {
                release: sample_release(),
                step: update::Step::Brew,
                log: vec![
                    "==> Upgrading 1 outdated package:".into(),
                    "sthbryan/tap/lena 0.2.0 -> 0.3.0".into(),
                    "==> Downloading https://github.com/Zovaris/lena/releases/download/v0.3.0/Lena-0.3.0-macos-universal.zip".into(),
                ],
            },
        );
    }),
    ("update-failed", |s| {
        updates_scene(
            s,
            update::Status::InstallFailed {
                release: sample_release(),
                error: update::Error::Untrusted,
            },
        );
    }),
    ("update-offline", |s| {
        updates_scene(s, update::Status::Failed(update::Failure::Offline))
    }),
    ("update-banner", |s| {
        banner_scene(s, update::Status::Available(sample_release()))
    }),
    ("update-banner-light", |s| {
        banner_scene(s, update::Status::Available(sample_release()));
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("es-update-banner", |s| {
        spanish(s);
        banner_scene(s, update::Status::Available(sample_release()));
    }),
    ("update-banner-failed", |s| {
        banner_scene(
            s,
            update::Status::InstallFailed {
                release: sample_release(),
                error: update::Error::Permission("/Applications".into()),
            },
        );
    }),
    ("update-ready", |s| updates_scene(s, ready())),
    ("es-update-ready", |s| {
        spanish(s);
        updates_scene(s, ready());
    }),
    ("update-banner-ready", |s| banner_scene(s, ready())),
    ("update-banner-ready-light", |s| {
        banner_scene(s, ready());
        s.settings.appearance = theme::Appearance::Light;
    }),
    ("es-update-banner-ready", |s| {
        spanish(s);
        banner_scene(s, ready());
    }),
    ("update-banner-later", |s| {
        banner_scene(s, ready());
        s.updater.folded = true;
    }),
    ("es-update-banner-later", |s| {
        spanish(s);
        banner_scene(s, ready());
        s.updater.folded = true;
    }),
    ("es-palette", |s| {
        spanish(s);
        scene(s, PROMPT);
        s.overlay = crate::app::Overlay::Picker(Picker::palette());
        if let Some(p) = s.picker_mut() {
            p.type_text("div");
        }
    }),
];

/// The hub open at `page` over the chrome, with a few recent projects and the first one in
/// the scene's tab.
pub fn hub_scene(s: &mut State, page: crate::chrome::hub::Page) {
    chrome_scene(s);
    s.updater.status = update::Status::NoReleases;
    s.projects = crate::projects::sample(crate::hosts::SAMPLE_NOW);
    FIXED_CLOCK.store(true, std::sync::atomic::Ordering::Relaxed);
    crate::chrome::hub::show(s, page);
}

/// Set by the updater scenes: the settings count the last check as five minutes ago.
pub static FIXED_CLOCK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A newer release with notes as GitHub writes them.
pub fn sample_release() -> update::Release {
    update::Release {
        tag: "v0.3.0".into(),
        notes: "## What's Changed\n\
* feat: check for updates from the app menu and install them in place by @sthbryan in https://github.com/Zovaris/lena/pull/41\n\
* fix: keep the sidebar's width when a group is renamed by @sthbryan in https://github.com/Zovaris/lena/pull/42\n\
\n\
**Full Changelog**: https://github.com/Zovaris/lena/compare/v0.2.0...v0.3.0\n"
            .into(),
        assets: Vec::new(),
    }
}

/// The newer release installed; the first poll fills in what the scene's tabs run.
fn ready() -> update::Status {
    update::Status::Ready {
        release: sample_release(),
        ending: Vec::new(),
    }
}

/// Settings ▸ General scrolled to its Updates section, the updater at `status`.
pub fn updates_scene(s: &mut State, status: update::Status) {
    chrome_scene(s);
    s.overlay = crate::app::Overlay::Settings;
    s.section = crate::chrome::settings_view::Section::General;
    s.updater.status = status;
    s.updater.checked = Some(1_000_000);
    FIXED_CLOCK.store(true, std::sync::atomic::Ordering::Relaxed);
    scrolled_to_end();
}

/// The window with the update banner at `status`.
pub fn banner_scene(s: &mut State, status: update::Status) {
    chrome_scene(s);
    s.updater.status = status;
    s.updater.banner = true;
}

/// The Appearance settings at the font list, with more fonts than fit and Menlo chosen. Only
/// fonts every Mac has, so the scene draws the same everywhere.
fn fonts_scene(s: &mut State) {
    chrome_scene(s);
    s.overlay = crate::app::Overlay::Settings;
    s.section = crate::chrome::settings_view::Section::Appearance;
    s.settings.font_family = "Menlo".into();
    s.fonts = crate::fonts::Fonts::fixed(&[
        theme::FAMILY,
        "Andale Mono",
        "Courier New",
        "Menlo",
        "Monaco",
        "PT Mono",
        "SF Mono",
    ]);
    scrolled_to_end();
    crate::chrome::settings_view::STOP_AT_TEXT.store(true, std::sync::atomic::Ordering::Relaxed);
}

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
    // The probe is off, so say where the shell is, as it would: without a folder the status bar
    // has nothing to show and draws as an empty band.
    s.tabs[0].place.cwd = Some(crate::tab::home().unwrap_or_else(|| "/Users/me".into()));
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
