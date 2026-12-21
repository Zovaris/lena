//! The window's state, how it starts, and the geometry the chrome leaves for the panes.

use std::path::PathBuf;

use rune::{Tx, Waker};

use super::Overlay;
use crate::panes::{self, Rect, Split, Tool};
use crate::probe::{Probe, System};
use crate::settings::{self, Key, Settings};
use crate::tab::{PaneAt, Tab, TabId};
use crate::theme::{self, Rgb, p};
use crate::{chrome, docker, groups, hosts, links, notify, passwords, shell, sysmon, tab, update};

/// Window size in points.
pub(crate) const SIZE: (f32, f32) = (960.0, 600.0);

pub struct State {
    pub(crate) settings: Settings,
    /// Set when the last tab closed on purpose, so quitting ends its shells rather than
    /// detaching from them.
    pub(crate) ending: bool,
    pub(crate) tabs: Vec<Tab>,
    pub(crate) active: usize,
    pub(crate) system: System,
    /// Whether the probe samples the shells; scenes turn it off and set fixed readings.
    pub(crate) probing: bool,
    pub(crate) probe: Option<Probe>,
    pub(crate) wake: Option<Waker>,
    /// Whether the window shows on screen, and whether it has focus: the probe does less
    /// while either is false.
    pub(crate) shown: bool,
    pub(crate) window_focused: bool,
    /// When the activity was last tracked, so the agents' times redraw as they tick over.
    pub(crate) tracked: Option<std::time::Instant>,
    /// The window title last set.
    pub(crate) title: String,
    /// The appearance last given to the window's native views (the materials behind the
    /// translucent chrome), so they match the palette.
    pub(crate) scheme: Option<theme::Appearance>,
    /// Where notifications go; none in scenes and tests.
    pub(crate) channels: Vec<Box<dyn notify::Channel>>,
    /// Whether the sidebar is open; closed, the tabs run along the top.
    pub(crate) sidebar: bool,
    /// Terminal only (⌘.): no sidebar, tabs, captions or status bar, only the terminal.
    pub(crate) focus: bool,
    /// Whether the pointer is at (or just left) the window buttons' corner in Terminal only.
    pub(crate) lights: bool,
    /// The tab whose preview card is open, while the pointer rests on its row.
    pub(crate) hovered: Option<usize>,
    /// The top tab whose close button the pointer is on; an inactive tab's button only shows
    /// then, so only then does it close the tab.
    pub(crate) over_close: Option<usize>,
    /// The settings modal, a picker or the hub, whichever is open.
    pub(crate) overlay: Overlay,
    /// The section the settings modal shows.
    pub(crate) section: chrome::settings_view::Section,
    /// The config file the settings modal writes to; `None` in scenes and tests.
    pub(crate) config: Option<PathBuf>,
    /// The system monitor's readings, sampled while a system pane shows.
    pub(crate) monitor: sysmon::Monitor,
    /// The Docker panel's containers and logs, asked for while a docker pane shows.
    pub(crate) docker: docker::Docker,
    /// The update check and install: where they stand, and the banner about a newer release.
    pub(crate) updater: update::Updater,
    /// The hosts to connect to, and the Tailscale status.
    pub(crate) hosts: hosts::Hosts,
    /// The recent project folders, and zoxide's.
    pub(crate) projects: crate::projects::Projects,
    /// The saved passwords' labels; their secrets stay in the Keychain.
    pub(crate) vault: passwords::Vault,
    /// The tab groups.
    pub(crate) groups: groups::Groups,
    /// A message shown at the bottom of the window until it expires, such as a keybinding that
    /// took over a default shortcut.
    /// The notice at the foot of the window and when it goes.
    pub(crate) notice: Option<(String, std::time::Instant)>,
    /// The toasts at the bottom right: notices from panes out of sight.
    pub(crate) toasts: chrome::toast::Toasts,
    /// Text on its way to agents, until it is known whether it got there.
    pub(crate) sending: Vec<crate::blocks::send::Sending>,
    /// The installed monospaced fonts, listed when the font picker first shows.
    pub(crate) fonts: crate::fonts::Fonts,
}

impl State {
    /// How many tabs have a pane connected to each SSH host, by host name.
    pub(crate) fn ssh_tabs(&self) -> std::collections::HashMap<String, usize> {
        let mut out = std::collections::HashMap::new();
        for tab in &self.tabs {
            let mut hosts: Vec<&str> = tab.panes.iter().filter_map(|p| p.place.ssh.as_deref()).collect();
            hosts.sort_unstable();
            hosts.dedup();
            for h in hosts {
                *out.entry(h.to_string()).or_insert(0) += 1;
            }
        }
        out
    }

    /// The window background: the SSH tint while the active tab is on SSH, if set.
    pub(crate) fn surface(&self) -> Rgb {
        match (&self.tabs[self.active].place.ssh, self.settings.ssh_tint()) {
            (Some(_), Some(tint)) => tint,
            _ => p().bg,
        }
    }

    /// Applies the settings after `keys` changed in the modal or from a shortcut: the theme,
    /// font and opacity for every pane of every tab, then writes those keys to the config.
    pub(crate) fn changed(&mut self, keys: &[Key]) {
        apply(&self.settings);
        for tab in &mut self.tabs {
            for pane in &mut tab.panes {
                pane.restyle();
            }
        }
        if let Some(path) = &self.config
            && let Err(e) = settings::save(path, &self.settings, keys)
        {
            eprintln!("lena: cannot save {}: {e}", path.display());
        }
    }

    /// Records macOS's appearance as the window reports it on each frame and, when it changed
    /// while the appearance follows the system, switches the palette and has every terminal
    /// send its rows again in it.
    pub(crate) fn follow_system(&self, dark: bool) {
        if !theme::set_system_dark(dark) || self.settings.appearance != theme::Appearance::System {
            return;
        }
        apply(&self.settings);
        for pane in self.tabs.iter().flat_map(|t| &t.panes) {
            if let Some(term) = &pane.term {
                term.repaint();
            }
        }
    }

    /// Picks a layout preset: Minimal closes the sidebar and keeps a short status bar, Terminal
    /// only hides both, the others show both.
    pub(crate) fn set_layout(&mut self, layout: settings::Layout) {
        use settings::Layout::{Full, Minimal, TerminalOnly};
        let full = !matches!(layout, Minimal | TerminalOnly);
        self.settings.layout = layout;
        self.settings.status_bar = layout != TerminalOnly;
        self.settings.context_panel = layout == Full;
        self.sidebar = full;
        self.focus = layout == TerminalOnly;
        self.changed(&[Key::Layout, Key::StatusBar, Key::ContextPanel]);
    }

    /// Changes the font size by `by` points, within the allowed range.
    pub(crate) fn step_font_size(&mut self, by: f32) {
        self.set_font_size(self.settings.font_size + by);
    }

    pub(crate) fn set_font_size(&mut self, size: f32) {
        let size = size.round().clamp(theme::MIN_SIZE, theme::MAX_SIZE);
        if size != self.settings.font_size {
            self.settings.font_size = size;
            self.changed(&[Key::FontSize]);
        }
    }

    /// Changes the window opacity by `by`, from 0.5 to 1.
    #[cfg(test)]
    pub(crate) fn step_opacity(&mut self, by: f32) {
        self.set_opacity(self.settings.opacity + by);
    }

    /// Sets the window opacity, in whole percent from 0.5 to 1.
    pub(crate) fn set_opacity(&mut self, opacity: f32) {
        let opacity = ((opacity * 100.0).round() / 100.0).clamp(0.5, 1.0);
        if opacity != self.settings.opacity {
            self.settings.opacity = opacity;
            self.changed(&[Key::Opacity]);
        }
    }

    /// Whether each pane shows its caption: on in the settings, not in Terminal only, and only
    /// where it adds something: with the tab row over the panes, a lone pane's caption would
    /// repeat its tab, so it shows only once the tab is split. The native panels (git, Docker,
    /// system) always have one: it is their header.
    pub(crate) fn captions_shown(&self) -> bool {
        let tab = &self.tabs[self.active];
        let layout = &tab.layout;
        let shown: Vec<_> = layout
            .all()
            .into_iter()
            .filter(|&id| layout.hidden != Some(id))
            .collect();
        let git = shown.iter().any(|&id| {
            tab.pane(id)
                .is_some_and(|p| matches!(p.kind, panes::PaneKind::Tool(t) if t.native()))
        });
        (self.settings.pane_captions || git) && !self.focus && (self.sidebar || shown.len() > 1 || git)
    }

    /// What the chrome takes from each side of the window.
    pub(crate) fn insets(&self) -> chrome::Insets {
        if self.focus {
            chrome::Insets::NONE
        } else {
            chrome::Insets::new(self.sidebar, self.status_bar_shown(), chrome::context::shown(self))
        }
    }

    /// Whether the status bar shows: on in the settings, not in Terminal only, and with
    /// something to say.
    pub(crate) fn status_bar_shown(&self) -> bool {
        self.settings.status_bar && !self.focus && !chrome::statusbar::empty(self)
    }

    /// The tabs' indices in the order the sidebar and the top tabs show them.
    pub(crate) fn order(&self) -> Vec<usize> {
        self.groups.order(&self.tabs, self.settings.group_tabs)
    }

    /// Where tab `id` is now, if it is still open.
    pub(crate) fn tab_at(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    /// The focused pane, for what acts on it later.
    pub(crate) fn focused_at(&self) -> PaneAt {
        let tab = &self.tabs[self.active];
        (tab.id, tab.focused().id)
    }

    /// The pane at `at`, if it is still open.
    pub(crate) fn pane_at(&mut self, (tab, pane): PaneAt) -> Option<&mut panes::Pane> {
        let i = self.tab_at(tab)?;
        self.tabs[i].pane_mut(pane)
    }

    /// Shows `message` at the foot of the window for a while.
    pub(crate) fn say(&mut self, message: impl Into<String>) {
        self.notice = Some((message.into(), std::time::Instant::now() + super::poll::NOTICE_FOR));
    }

    /// Goes to the tab `by` places from the active one in the shown order, wrapping around.
    pub(crate) fn step_tab(&mut self, by: isize) {
        let order = self.order();
        let n = order.len() as isize;
        let at = order.iter().position(|&i| i == self.active).unwrap_or(0) as isize;
        self.active = order[(at + by).rem_euclid(n) as usize];
    }

    /// Opens a tab after the active one, in the active tab's folder, and switches to it.
    pub(crate) fn open_tab(&mut self) {
        let here = self.tabs.get(self.active).and_then(|t| t.place.cwd.clone());
        self.open_tab_with(Vec::new(), here);
    }

    /// Opens a tab after the active one in `here` (the app's folder when `None`) and switches
    /// to it.
    /// The tab joins the group for the project `here` is in.
    pub(crate) fn open_tab_in(&mut self, here: Option<PathBuf>) {
        let origin = groups::Origin::at(here.as_deref());
        self.open_tab_with(Vec::new(), here);
        self.tabs[self.active].group.id = self.groups.for_origin(origin);
    }

    /// Opens a tab after the active one running `argv` (an `ssh` command, say) and switches to it.
    pub(crate) fn open_tab_running(&mut self, argv: Vec<String>) {
        self.open_tab_with(argv, None);
    }

    pub(crate) fn open_tab_with(&mut self, argv: Vec<String>, here: Option<PathBuf>) {
        let mut tab = Tab::new(argv, here, self.tabs[self.active].requested.get());
        tab.scrollback = self.settings.scrollback;
        tab.group.id = self.current_group();
        if let Some(wake) = &self.wake {
            tab.start(wake.clone());
        }
        self.active += 1;
        self.tabs.insert(self.active, tab);
        self.hovered = None;
        self.watch();
    }

    /// Opens a tab after the active one attached to server session `id`, and switches to it.
    pub(crate) fn attach_tab(&mut self, id: u64) {
        let mut tab = Tab::new(Vec::new(), None, self.tabs[self.active].requested.get());
        tab.scrollback = self.settings.scrollback;
        tab.panes[0].session = Some(id);
        if let Some(wake) = &self.wake {
            tab.start(wake.clone());
        }
        self.active += 1;
        self.tabs.insert(self.active, tab);
        self.hovered = None;
        self.watch();
    }

    /// Closes tab `i`, ending its shell; false when it is the last one, which leaves the window
    /// with nothing to show.
    pub(crate) fn close(&mut self, i: usize) -> bool {
        if self.tabs.len() == 1 {
            return false;
        }
        if i < self.tabs.len() {
            self.tabs.remove(i);
            self.hovered = None;
            if self.active > i || self.active == self.tabs.len() {
                self.active -= 1;
            }
            self.watch();
        }
        true
    }

    /// Opens the settings, closing the hub or a picker first: one modal at a time.
    pub(crate) fn open_settings(&mut self) {
        self.open(Overlay::Settings);
    }

    /// [`Self::close`], quitting after the last tab.
    pub(crate) fn close_or_quit(&mut self, i: usize, tx: &mut Tx) {
        if !self.close(i) {
            self.ending = true;
            tx.quit();
        }
    }

    /// Tells the probe how the window is seen, so it samples no more than that needs.
    pub(crate) fn seen(&self) {
        if let Some(probe) = &self.probe {
            probe.set_mode(match (self.shown, self.window_focused) {
                (false, _) => crate::probe::Mode::Hidden,
                (true, false) => crate::probe::Mode::Unfocused,
                (true, true) => crate::probe::Mode::Active,
            });
        }
    }

    /// Tells the probe which shells to sample.
    pub(crate) fn watch(&self) {
        if let Some(probe) = &self.probe {
            probe.watch(self.tabs.iter().flat_map(Tab::pids).collect());
        }
    }

    /// Opens `tool` in a pane split off the active tab's focused pane in `split`'s direction, or
    /// closes it when the tab already shows it.
    pub(crate) fn open_tool(&mut self, tool: Tool, split: Split) {
        self.tabs[self.active].open_tool(tool, split, self.wake.as_ref());
        self.watch();
    }
}

/// The room for the panes in a window of `w` × `h` points, inside what the chrome takes, in the
/// body's own points.
pub(crate) fn body_area((w, h): (f32, f32), i: chrome::Insets) -> Rect {
    [
        0.0,
        0.0,
        (w - i.left - i.right).max(0.0),
        (h - i.top - i.bottom).max(0.0),
    ]
}

/// The room for the panes with the sidebar (else the tab row), the status bar and the context
/// panel as given.
pub(crate) fn area_with(size: (f32, f32), sidebar: bool, status_bar: bool, context: bool) -> Rect {
    body_area(size, chrome::Insets::new(sidebar, status_bar, context))
}

/// The grid that fits a window of `w` × `h` points with a single pane and the status bar.
pub(crate) fn grid_size(size: (f32, f32), sidebar: bool) -> (u16, u16) {
    panes::cells(area_with(size, sidebar, true, false))
}

/// Points the settings at the theme, the font and the window opacity, which the terminal
/// threads read too.
pub(crate) fn apply(settings: &Settings) {
    theme::set_theme(settings.theme, settings.appearance.light(theme::system_dark()));
    crate::i18n::set(settings.language);
    theme::set_font(&settings.font_family, settings.font_size);
    theme::set_opacity(settings.opacity);
    theme::set_translucent(settings.translucent_chrome);
    tab::LIGATURES.store(settings.ligatures, std::sync::atomic::Ordering::Relaxed);
    shell::ENABLED.store(settings.shell_integration, std::sync::atomic::Ordering::Relaxed);
    links::set_issue_url(settings.issue_url.clone());
}

pub(crate) fn init() -> State {
    let mut s = State {
        // Scenes and tests draw an opaque window, so they don't depend on the desktop behind,
        settings: Settings {
            opacity: 1.0,
            // And in English, whatever the Mac's language.
            language: crate::i18n::Language::En,
            // And with the sidebar the scenes were drawn with, whatever new configs start in.
            layout: settings::Layout::Balanced,
            ..Settings::default()
        },
        tabs: vec![Tab::new(Vec::new(), None, grid_size(SIZE, true))],
        active: 0,
        system: System::default(),
        probing: true,
        probe: None,
        wake: None,
        shown: true,
        window_focused: true,
        tracked: None,
        title: String::new(),
        scheme: None,
        channels: Vec::new(),
        sidebar: true,
        focus: false,
        lights: false,
        hovered: None,
        over_close: None,
        overlay: Overlay::None,
        section: chrome::settings_view::Section::default(),
        config: None,
        monitor: sysmon::Monitor::default(),
        docker: docker::Docker::default(),
        updater: update::Updater::default(),
        hosts: hosts::Hosts::default(),
        projects: crate::projects::Projects::default(),
        vault: passwords::Vault::default(),
        ending: false,
        groups: groups::Groups::default(),
        notice: None,
        toasts: Default::default(),
        // Scenes and tests offer the same fonts on every Mac.
        sending: Vec::new(),
        fonts: crate::fonts::Fonts::fixed(&[theme::FAMILY, "Menlo", "SF Mono"]),
    };
    s.groups.sync(&mut s.tabs);
    s
}
