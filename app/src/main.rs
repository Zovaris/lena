//! The terminal's macOS app: one Rune window with a tab per shell, each on its own PTY.
//!
//! `cargo run` opens the window. With `--features tooling`, `cargo run --features tooling --
//! --snap out.png --scene basics --realtime --settle` renders a scene headless; see `cargo xtask
//! snapshot`. `cargo run --release -- --bench` measures frame cost; see `bench`.

mod actions;
mod activity;
mod bench;
mod blocks;
mod bundle;
mod chrome;
mod copymode;
mod docker;
mod find;
mod fuzzy;
mod gitview;
mod groups;
mod gutter;
mod hosts;
mod keymap;
mod keys;
mod links;
mod mux;
mod notify;
mod panes;
mod passwords;
mod picker;
mod pr;
mod probe;
mod quick;
#[cfg(any(test, feature = "tooling"))]
mod scenes;
mod selection;
mod settings;
mod shell;
mod sysmon;
mod tab;
mod theme;
mod update;
mod vt;

use std::path::PathBuf;
use std::time::Duration;

use ghostty_vt::key::Mods as VMods;
use ghostty_vt::mouse::{Action as MouseAction, Button as MouseButton};
use rune::{
    Align, App, AppSpec, Cursor, Cx, Drag, El, Ime, ImePurpose, Key, KeyEvent, MaterialParams, OptionAsAlt, Phase,
    Side, SystemMaterial, Tx, Waker, WheelEvent, col, grid,
};

use actions::Action;
use panes::{Pane, Rect, Split, Tool};
use picker::{Picker, Response};
use probe::{Probe, System};
use selection::{Point, Selection, Unit};
use settings::Settings;
use tab::{Tab, style};
use theme::{Rgb, backdrop, cell_h, cell_w, color, p};
use vt::{Handle, MouseInput};

/// Blur radius behind a translucent window, in points.
const BLUR: f32 = 30.0;

/// Window size in points.
const SIZE: (f32, f32) = (960.0, 600.0);

/// How long the PTY must stay quiet before a headless capture counts the screen as settled.
const QUIET: Duration = Duration::from_millis(400);

static FONTS: &[&[u8]] = &[
    include_bytes!("../fonts/JetBrainsMono-Regular.ttf"),
    include_bytes!("../fonts/JetBrainsMono-Bold.ttf"),
    include_bytes!("../fonts/JetBrainsMono-Italic.ttf"),
    include_bytes!("../fonts/JetBrainsMono-BoldItalic.ttf"),
    include_bytes!("../fonts/SymbolsNerdFontMono-Regular.ttf"),
];

pub struct State {
    settings: Settings,
    /// Set when the last tab closed on purpose, so quitting ends its shells rather than
    /// detaching from them.
    ending: bool,
    tabs: Vec<Tab>,
    active: usize,
    system: System,
    /// Whether the probe samples the shells; scenes turn it off and set fixed readings.
    probing: bool,
    probe: Option<Probe>,
    wake: Option<Waker>,
    /// The window title last set.
    title: String,
    /// Where notifications go; none in scenes and tests.
    channels: Vec<Box<dyn notify::Channel>>,
    /// Whether the sidebar is open; closed, the tabs run along the top.
    sidebar: bool,
    /// Terminal only (⌘.): no sidebar, tabs, captions or status bar, only the terminal.
    focus: bool,
    /// Whether the pointer is at (or just left) the window buttons' corner in Terminal only.
    lights: bool,
    /// The tab whose preview card is open, while the pointer rests on its row.
    hovered: Option<usize>,
    /// The top tab whose close button the pointer is on; an inactive tab's button only shows
    /// then, so only then does it close the tab.
    over_close: Option<usize>,
    /// Whether the settings modal is open, and the section it shows.
    modal: bool,
    section: chrome::settings::Section,
    /// The config file the settings modal writes to; `None` in scenes and tests.
    config: Option<PathBuf>,
    /// The projects picker or the command palette, while one is open.
    picker: Option<Picker>,
    /// The help overlay (⌘/), while it is open.
    help: Option<chrome::help::Help>,
    /// The system monitor's readings, sampled while a system pane shows.
    monitor: sysmon::Monitor,
    /// The Docker panel's containers and logs, asked for while a docker pane shows.
    docker: docker::Docker,
    /// The last update check's answer, and the check while it runs.
    update: update::Status,
    check: Option<update::Check>,
    /// The hosts to connect to, and the Tailscale status.
    hosts: hosts::Hosts,
    /// The saved passwords' labels; their secrets stay in the Keychain.
    vault: passwords::Vault,
    /// The tab groups.
    groups: groups::Groups,
    /// A message shown at the bottom of the window until it expires, such as a keybinding that
    /// took over a default shortcut.
    notice: Option<(String, std::time::Instant)>,
}

impl State {
    /// The window background: the SSH tint while the active tab is on SSH, if set.
    fn surface(&self) -> Rgb {
        match (&self.tabs[self.active].place.ssh, self.settings.ssh_tint()) {
            (Some(_), Some(tint)) => tint,
            _ => p().bg,
        }
    }

    /// Applies the settings after `keys` changed in the modal or from a shortcut: the theme,
    /// font and opacity for every pane of every tab, then writes those keys to the config.
    pub fn changed(&mut self, keys: &[&str]) {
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

    /// Picks a layout preset: Minimal closes the sidebar and keeps a short status bar, Terminal
    /// only hides both, the others show both.
    pub fn set_layout(&mut self, layout: settings::Layout) {
        use settings::Layout::{Full, Minimal, TerminalOnly};
        let full = !matches!(layout, Minimal | TerminalOnly);
        self.settings.layout = layout;
        self.settings.status_bar = layout != TerminalOnly;
        self.settings.context_panel = layout == Full;
        self.sidebar = full;
        self.focus = layout == TerminalOnly;
        self.changed(&["layout", "status-bar", "context-panel"]);
    }

    /// Changes the font size by `by` points, within the allowed range.
    pub fn step_font_size(&mut self, by: f32) {
        self.set_font_size(self.settings.font_size + by);
    }

    pub fn set_font_size(&mut self, size: f32) {
        let size = size.round().clamp(theme::MIN_SIZE, theme::MAX_SIZE);
        if size != self.settings.font_size {
            self.settings.font_size = size;
            self.changed(&["font-size"]);
        }
    }

    /// Changes the window opacity by `by`, from 0.5 to 1.
    pub fn step_opacity(&mut self, by: f32) {
        let opacity = ((self.settings.opacity + by) * 100.0).round() / 100.0;
        self.settings.opacity = opacity.clamp(0.5, 1.0);
        self.changed(&["opacity"]);
    }

    /// Whether each pane shows its caption: on in the settings, and not in Terminal only.
    fn captions_shown(&self) -> bool {
        self.settings.pane_captions && !self.focus
    }

    /// What the chrome takes from each side of the window.
    fn insets(&self) -> chrome::Insets {
        if self.focus {
            chrome::Insets::NONE
        } else {
            chrome::Insets::new(self.sidebar, self.status_bar_shown(), chrome::context::shown(self))
        }
    }

    /// Whether the status bar shows: on in the settings, and not in Terminal only.
    fn status_bar_shown(&self) -> bool {
        self.settings.status_bar && !self.focus
    }

    /// The tabs' indices in the order the sidebar and the top tabs show them.
    fn order(&self) -> Vec<usize> {
        self.groups.order(&self.tabs, self.settings.group_tabs)
    }

    /// Goes to the tab `by` places from the active one in the shown order, wrapping around.
    fn step_tab(&mut self, by: isize) {
        let order = self.order();
        let n = order.len() as isize;
        let at = order.iter().position(|&i| i == self.active).unwrap_or(0) as isize;
        self.active = order[(at + by).rem_euclid(n) as usize];
    }

    /// Opens a tab after the active one, in the active tab's folder, and switches to it.
    fn open_tab(&mut self) {
        let here = self.tabs.get(self.active).and_then(|t| t.place.cwd.clone());
        self.open_tab_with(Vec::new(), here);
    }

    /// Opens a tab after the active one in `here` (the app's folder when `None`) and switches
    /// to it.
    /// The tab joins the group for the project `here` is in.
    fn open_tab_in(&mut self, here: Option<PathBuf>) {
        let origin = groups::Origin::at(here.as_deref());
        self.open_tab_with(Vec::new(), here);
        self.tabs[self.active].group.id = self.groups.for_origin(origin);
    }

    /// Opens a tab after the active one running `argv` (an `ssh` command, say) and switches to it.
    fn open_tab_running(&mut self, argv: Vec<String>) {
        self.open_tab_with(argv, None);
    }

    fn open_tab_with(&mut self, argv: Vec<String>, here: Option<PathBuf>) {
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
    fn attach_tab(&mut self, id: u64) {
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
    fn close(&mut self, i: usize) -> bool {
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

    /// Opens the settings, closing the help overlay or a picker first: one modal at a time.
    pub fn open_settings(&mut self) {
        self.help = None;
        self.picker = None;
        self.modal = true;
    }

    /// [`Self::close`], quitting after the last tab.
    pub fn close_or_quit(&mut self, i: usize, tx: &mut Tx) {
        if !self.close(i) {
            self.ending = true;
            tx.quit();
        }
    }

    /// Tells the probe which shells to sample.
    fn watch(&self) {
        if let Some(probe) = &self.probe {
            probe.watch(self.tabs.iter().flat_map(Tab::pids).collect());
        }
    }

    /// Opens `tool` in a pane split off the active tab's focused pane in `split`'s direction, or
    /// closes it when the tab already shows it.
    pub fn open_tool(&mut self, tool: Tool, split: Split) {
        self.tabs[self.active].open_tool(tool, split, self.wake.as_ref());
        self.watch();
    }

    /// Runs `action`; the outcome says what is left for the window to do.
    pub fn run(&mut self, action: Action) -> Outcome {
        let n = self.tabs.len();
        let tab = &mut self.tabs[self.active];
        match action {
            Action::NewTab => self.open_tab(),
            Action::NewGroup => self.open_tab_in_new_group(),
            Action::MoveToGroup => {
                (self.modal, self.help) = (false, None);
                self.picker = Some(Picker::groups(&self.groups, self.current_group()));
            }
            Action::RenameGroup => self.start_rename(self.current_group()),
            Action::CloseGroup => return Outcome::CloseGroup(self.current_group()),
            Action::ClosePane => {
                let focus = tab.layout.focus;
                if !tab.close_pane(focus) {
                    return if self.close(self.active) {
                        Outcome::Done
                    } else {
                        self.ending = true;
                        Outcome::Quit
                    };
                }
                self.watch();
            }
            // Tabs go by the order the sidebar and the top tabs show them.
            Action::NextTab => self.step_tab(1),
            Action::PrevTab => self.step_tab(-1),
            Action::GoToTab(i) => self.active = self.order()[i.min(n - 1)],
            Action::LastTab => self.active = self.order()[n - 1],
            Action::MoveTab(by) => self.move_tab_by(by),
            Action::ToggleSidebar => self.sidebar = !self.sidebar,
            Action::ContextPanel => chrome::context::toggle(self),
            Action::StatusBar => {
                self.settings.status_bar = !self.settings.status_bar;
                self.changed(&["status-bar"]);
            }
            Action::FocusMode => {
                self.focus = !self.focus;
                self.lights = false;
                self.hovered = None;
            }
            Action::Settings => self.open_settings(),
            Action::Help => {
                self.modal = false;
                self.picker = None;
                chrome::help::toggle(self);
            }
            Action::CheckUpdates => chrome::help::check_updates(self),
            Action::Sessions => {
                let Some(socket) = mux::active() else {
                    return Outcome::Unhandled;
                };
                self.modal = false;
                self.help = None;
                self.picker = match mux::client::list(socket) {
                    Ok(list) => Some(Picker::sessions(list)),
                    Err(e) => {
                        eprintln!("lena: cannot list the sessions: {e}");
                        None
                    }
                };
            }
            Action::DetachTab => {
                if mux::active().is_none() {
                    return Outcome::Unhandled;
                }
                if n == 1 {
                    return Outcome::Quit;
                }
                for term in tab.panes.iter().filter_map(|p| p.term.as_ref()) {
                    term.detach();
                }
                self.close(self.active);
            }
            Action::Find => find::open(tab.focused_mut()),
            Action::FindNext => find::step(tab.focused(), false),
            Action::FindPrev => find::step(tab.focused(), true),
            Action::Copy => {
                let pane = tab.focused();
                return pane.selected_text().map_or(Outcome::Unhandled, Outcome::Copy);
            }
            Action::Paste => return Outcome::Paste,
            Action::Split(split) => {
                tab.split(split, self.wake.as_ref());
                self.watch();
            }
            Action::Focus(dir) => {
                tab.layout.move_focus(dir);
            }
            Action::Resize(dir) => {
                tab.layout.resize(dir, panes::STEP);
            }
            Action::Zoom => {
                tab.layout.toggle_zoom();
            }
            Action::RotatePanes => {
                tab.layout.rotate();
            }
            Action::Drawer => {
                tab.toggle_drawer(self.wake.as_ref());
                self.watch();
            }
            Action::Tool(tool) => self.open_tool(tool, Split::Right),
            Action::Ports => sysmon::open_ports(self),
            Action::Projects | Action::Palette | Action::Connect | Action::PastePassword => {
                let host = tab.place.ssh.clone();
                let kind = match action {
                    Action::Projects => picker::Kind::Projects,
                    Action::Connect => picker::Kind::Hosts,
                    Action::PastePassword => picker::Kind::Passwords,
                    _ => picker::Kind::Palette,
                };
                self.modal = false;
                self.help = None;
                self.picker = match &self.picker {
                    Some(p) if p.kind == kind => None,
                    _ => Some(match kind {
                        picker::Kind::Projects => Picker::projects(),
                        picker::Kind::Hosts => Picker::hosts(&self.hosts),
                        picker::Kind::Passwords => Picker::passwords(&self.vault, host.as_deref()),
                        picker::Kind::Palette | picker::Kind::Sessions | picker::Kind::Groups => Picker::palette(),
                    }),
                };
            }
            Action::CopyMode => {
                let pane = tab.focused_mut();
                if pane.copy.is_some() {
                    copymode::close(pane);
                } else {
                    pane.quick = None;
                    copymode::open(pane);
                }
            }
            Action::QuickSelect => {
                let pane = tab.focused_mut();
                if pane.quick.take().is_none() {
                    copymode::close(pane);
                    quick::open(pane);
                }
            }
            Action::ScrollPage(pages) if !tab.focused_mut().page(pages) => return Outcome::Unhandled,
            Action::ScrollPage(_) => {}
            Action::ScrollToEdge(bottom) => {
                let pane = tab.focused_mut();
                let Some(term) = pane.term.as_ref().filter(|t| t.scrollable()) else {
                    return Outcome::Unhandled;
                };
                // Past the longest history the setting allows, so it lands on the edge.
                term.scroll(vt::Scroll::Lines(if bottom { 1 } else { -1 } * 2_000_000));
            }
            Action::PrevPrompt | Action::NextPrompt => {
                let pane = tab.focused_mut();
                if let Some(term) = pane.term.as_ref().filter(|t| t.scrollable()) {
                    let n = if action == Action::PrevPrompt { -1 } else { 1 };
                    term.scroll(vt::Scroll::Prompts(n));
                }
            }
            Action::CopyOutput | Action::CopyCommand | Action::Rerun | Action::PrevFailed | Action::NextFailed => {
                return gutter::act(tab.focused_mut(), action);
            }
            Action::Clear => {
                let pane = tab.focused_mut();
                pane.selection = None;
                if let Some(term) = &pane.term {
                    term.clear();
                }
            }
            Action::Send(bytes) => {
                let pane = tab.focused_mut();
                pane.selection = None;
                if let Some(term) = &pane.term {
                    term.text(bytes.into());
                }
            }
        }
        Outcome::Done
    }
}

/// What an action leaves for the window to do once the state has changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// The action did not apply, so the key goes on.
    Unhandled,
    /// The last tab closed.
    Quit,
    Copy(String),
    /// Paste the clipboard into the focused pane.
    Paste,
    /// Close this group, asking first when something runs in it.
    CloseGroup(groups::GroupId),
}

/// The room for the panes in a window of `w` × `h` points, inside what the chrome takes, in the
/// body's own points.
fn body_area((w, h): (f32, f32), i: chrome::Insets) -> Rect {
    [
        0.0,
        0.0,
        (w - i.left - i.right).max(0.0),
        (h - i.top - i.bottom).max(0.0),
    ]
}

/// The room for the panes with the sidebar (else the tab row), the status bar and the context
/// panel as given.
fn area_with(size: (f32, f32), sidebar: bool, status_bar: bool, context: bool) -> Rect {
    body_area(size, chrome::Insets::new(sidebar, status_bar, context))
}

/// The grid that fits a window of `w` × `h` points with a single pane and the status bar.
fn grid_size(size: (f32, f32), sidebar: bool) -> (u16, u16) {
    panes::cells(area_with(size, sidebar, true, false))
}

/// Points the settings at the theme, the font and the window opacity, which the terminal
/// threads read too.
fn apply(settings: &Settings) {
    theme::set_theme(settings.theme);
    theme::set_font(settings.font, settings.font_size);
    theme::set_opacity(settings.opacity);
    theme::set_translucent(settings.translucent_chrome);
    tab::LIGATURES.store(settings.ligatures, std::sync::atomic::Ordering::Relaxed);
    shell::ENABLED.store(settings.shell_integration, std::sync::atomic::Ordering::Relaxed);
    links::set_issue_url(settings.issue_url.clone());
}

fn init() -> State {
    let mut s = State {
        // Scenes and tests draw an opaque window, so they don't depend on the desktop behind.
        settings: Settings {
            opacity: 1.0,
            ..Settings::default()
        },
        tabs: vec![Tab::new(Vec::new(), None, grid_size(SIZE, true))],
        active: 0,
        system: System::default(),
        probing: true,
        probe: None,
        wake: None,
        title: String::new(),
        channels: Vec::new(),
        sidebar: true,
        focus: false,
        lights: false,
        hovered: None,
        over_close: None,
        modal: false,
        section: chrome::settings::Section::default(),
        config: None,
        picker: None,
        help: None,
        monitor: sysmon::Monitor::default(),
        docker: docker::Docker::default(),
        update: update::Status::default(),
        check: None,
        hosts: hosts::Hosts::default(),
        vault: passwords::Vault::default(),
        ending: false,
        groups: groups::Groups::default(),
        notice: None,
    };
    s.groups.sync(&mut s.tabs);
    s
}

fn setup(s: &mut State, wake: Waker) {
    if s.probing {
        s.settings = Settings::load();
        s.config = settings::path();
        s.sidebar = !matches!(
            s.settings.layout,
            settings::Layout::Minimal | settings::Layout::TerminalOnly
        );
        s.focus = s.settings.layout == settings::Layout::TerminalOnly;
        for tab in &mut s.tabs {
            tab.scrollback = s.settings.scrollback;
        }
    }
    apply(&s.settings);
    if s.probing {
        let conflicts = keymap::install(&s.settings.keybinds);
        for c in &conflicts {
            eprintln!("lena: keybind: {}", c.message());
        }
        s.notice = match conflicts.as_slice() {
            [] => None,
            [one] => Some(one.message()),
            [first, rest @ ..] => Some(format!("{} (and {} more; see the log)", first.message(), rest.len())),
        }
        .map(|m| (m, std::time::Instant::now()));
    }
    if s.probing && s.settings.persist_sessions && mux::enable() {
        restore(s);
    }
    for tab in &mut s.tabs {
        tab.start(wake.clone());
    }
    if s.probing {
        match Probe::start(wake.clone()) {
            Ok(probe) => s.probe = Some(probe),
            Err(e) => eprintln!("lena: cannot start the status probe: {e}"),
        }
        notify::listen(wake.clone());
        s.hosts = hosts::Hosts::load(wake.clone());
        s.vault = passwords::Vault::load();
        s.channels.push(Box::new(notify::System));
    }
    s.wake = Some(wake);
    s.watch();
}

/// Puts back the tabs and splits saved when the app last quit with its shells detached; each
/// pane attaches to its session when it starts.
fn restore(s: &mut State) {
    let Some(saved) = mux::layout::path()
        .and_then(|p| mux::layout::take(&p))
        .or_else(|| mux::layout::legacy_path().and_then(|p| mux::layout::take(&p)))
    else {
        return;
    };
    let size = s.tabs[0].requested.get();
    s.active = saved.active;
    let (saved_groups, members) = (saved.groups.clone(), saved.members());
    s.tabs = saved.into_tabs(size, s.settings.scrollback);
    s.groups.restore(saved_groups, &mut s.tabs, &members);
}

/// When the window closes: with sessions in the server, saves the layout and detaches from its
/// shells, unless the last tab closed on purpose, which ends them.
fn on_close(s: &mut State, _: &mut Tx) {
    let Some(socket) = mux::active() else { return };
    let panes = || s.tabs.iter().flat_map(|t| t.panes.iter());
    if s.ending {
        for id in panes().filter_map(|p| p.term.as_ref()?.session) {
            let _ = mux::client::kill(socket, id);
        }
        return;
    }
    for term in panes().filter_map(|p| p.term.as_ref()) {
        term.detach();
    }
    if let Some(path) = mux::layout::path() {
        let saved = mux::layout::Saved::of(&s.tabs, s.active).with_groups(&s.groups, &s.tabs);
        if let Err(e) = mux::layout::save(&path, &saved) {
            eprintln!("lena: cannot save the layout: {e}");
        }
    }
}

fn poll(s: &mut State, _: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    for tab in &mut s.tabs {
        changed |= tab.pump();
    }
    if s.tabs.iter().any(|t| t.panes.iter().any(Pane::exited)) {
        if let Some(i) = s.tabs.iter_mut().position(|t| !t.reap()) {
            s.close_or_quit(i, tx);
        }
        s.watch();
        changed = true;
    }
    if let Some(report) = s.probe.as_ref().and_then(Probe::latest) {
        for pane in s.tabs.iter_mut().flat_map(|t| t.panes.iter_mut()) {
            if let Some(place) = pane.pid().and_then(|pid| report.places.get(&pid)) {
                if let Some(host) = place.ssh.as_deref().filter(|_| place.ssh != pane.place.ssh) {
                    s.hosts.remember(host);
                }
                pane.place = place.clone();
            }
        }
        s.system = report.system;
        changed = true;
    }
    changed |= track(s);
    if s.notice.as_ref().is_some_and(|(_, at)| at.elapsed() > NOTICE_FOR) {
        s.notice = None;
        changed = true;
    }
    changed |= groups::poll(s) | s.groups.sync(&mut s.tabs);
    changed |= chrome::help::poll(s);
    changed |= sysmon::poll(s);
    changed |= docker::poll(s);
    changed |= s.hosts.poll();
    let title = s.tabs[s.active].title();
    if title != s.title {
        tx.set_title(title.clone());
        s.title = title;
    }
    changed
}

/// Updates each pane's activity, posts the notifications they ask for, and switches to the
/// pane whose notification was clicked; true when any activity changed. A tab shows its focused
/// pane's activity.
fn track(s: &mut State) -> bool {
    let clicked = notify::take_clicks();
    if let Some((i, id)) = clicked.iter().rev().find_map(|pid| {
        s.tabs
            .iter()
            .enumerate()
            .find_map(|(i, t)| t.panes.iter().find(|p| p.pid() == Some(*pid)).map(|p| (i, p.id)))
    }) {
        s.active = i;
        s.tabs[i].layout.focus = id;
        notify::bring_to_front();
    }
    let now = std::time::Instant::now();
    let mut changed = !clicked.is_empty();
    let mut focused = None;
    for (i, tab) in s.tabs.iter_mut().enumerate() {
        let focus = tab.layout.focus;
        for pane in &mut tab.panes {
            let before = pane.activity().clone();
            let active = i == s.active && pane.id == focus;
            for notice in pane.track(active, now) {
                if !s.channels.is_empty()
                    && notify::should_post(active, *focused.get_or_insert_with(notify::app_focused))
                {
                    notify::post(&s.channels, &notice, pane.pid());
                }
            }
            changed |= *pane.activity() != before;
        }
    }
    changed
}

fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.groups.renaming.is_some() && ev.key == Key::Escape {
        s.finish_rename(false);
        return true;
    }
    if let Key::Command(c) = ev.key
        && !ev.mods.ctrl
        && !ev.mods.alt
        && let Some(done) = window_shortcut(s, c, tx)
    {
        return done;
    }
    if s.modal {
        return false;
    }
    if s.help.is_some() {
        if actions::of(ev) == Some(Action::Help) {
            return perform(s, Action::Help, tx);
        }
        return chrome::help::on_key(s, ev, tx);
    }
    if s.picker.is_some() {
        return on_picker_key(s, ev, tx);
    }
    if sysmon::focused(s) && sysmon::on_key(s, ev) {
        return true;
    }
    if docker::focused(s) && docker::on_key(s, ev, tx) {
        return true;
    }
    let tab = s.tabs[s.active].focused_mut();
    if let Some(hits) = tab.quick.take() {
        if let Key::Text(t) = &ev.key
            && !ev.mods.cmd
            && let Some((text, paste)) = quick::pick(&hits, t)
        {
            if paste && let Some(term) = &tab.term {
                term.paste(text.clone());
            }
            tx.copy(text);
            return true;
        }
        if actions::of(ev) == Some(Action::QuickSelect) {
            return true;
        }
    }
    if tab.copy.is_some() && !ev.mods.cmd {
        if let copymode::Outcome::Copy(text) = copymode::on_key(tab, ev) {
            tx.copy(text);
        }
        return true;
    }
    if let Some(Action::ScrollPage(pages)) = actions::of(ev)
        && tab.page(pages)
    {
        return true;
    }
    if tab.find.is_some() && !ev.mods.cmd {
        find::on_key(tab, ev);
        return true;
    }
    // The commit box keeps the editing keys a field has, ⌘ ones included.
    if let Some(git) = tab.git.as_deref_mut()
        && let Some(copy) = git.commit_key(ev)
    {
        if let Some(text) = copy {
            tx.copy(text);
        }
        return true;
    }
    // Shift+PageUp/PageDown scrolled above when they could; otherwise the program gets them.
    if let Some(action) = actions::of(ev).filter(|a| !matches!(a, Action::ScrollPage(_))) {
        return perform(s, action, tx);
    }
    let tab = s.tabs[s.active].focused_mut();
    if let Some(git) = &mut tab.git {
        let took = git.on_key(ev);
        gitview::serve(s, tx);
        return took;
    }
    match (&tab.term, keys::input(ev, tx.key_base())) {
        (Some(term), Some(input)) => {
            term.key(input);
            true
        }
        _ => false,
    }
}

/// Shortcuts that also work while the settings are open: ⌘, opens and closes them, ⌘+ and ⌘−
/// change the font size, ⌘0 resets it.
fn window_shortcut(s: &mut State, c: char, tx: &mut Tx) -> Option<bool> {
    match c {
        ',' if s.modal => chrome::settings::close(s, tx),
        ',' => s.open_settings(),
        '=' | '+' => s.step_font_size(1.0),
        '-' | '_' => s.step_font_size(-1.0),
        '0' => s.set_font_size(theme::DEFAULT_SIZE),
        _ => return None,
    }
    Some(true)
}

/// A key while a picker is open: ⌘P and ⌘⇧P switch or close it, any other key stays in it.
/// Picking a project opens it in a new tab; picking an action closes the picker and runs it.
fn on_picker_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if let Some(action @ (Action::Projects | Action::Palette | Action::Connect | Action::PastePassword)) =
        actions::of(ev)
    {
        return perform(s, action, tx);
    }
    let Some(picker) = &mut s.picker else { return false };
    match picker.on_key(ev) {
        Response::Keep => {}
        Response::Close => s.picker = None,
        Response::Pick(picker::Pick::Kill(id)) => {
            // The picker stays open on the rest.
            if let Some(socket) = mux::active()
                && let Err(e) = mux::client::kill(socket, id)
            {
                eprintln!("lena: cannot end session {id}: {e}");
            }
        }
        Response::Pick(pick) => {
            s.picker = None;
            match pick {
                picker::Pick::Open(dir) => s.open_tab_in(Some(dir)),
                picker::Pick::Attach(id) => s.attach_tab(id),
                picker::Pick::Kill(_) => {}
                picker::Pick::Run(action) => {
                    perform(s, action, tx);
                }
                picker::Pick::Connect { argv, split: false } => s.open_tab_running(argv),
                picker::Pick::Connect { argv, split: true } => {
                    s.tabs[s.active].split_running(argv, Split::Right, s.wake.as_ref());
                    s.watch();
                }
                picker::Pick::Password(label) => passwords::paste(s, &label),
                picker::Pick::Group(Some(id)) => s.move_tab(s.active, id, None),
                picker::Pick::Group(None) => s.move_to_new_group(),
            }
        }
    }
    true
}

/// Runs `action` and does what it leaves for the window; false when it did not apply.
fn perform(s: &mut State, action: Action, tx: &mut Tx) -> bool {
    match s.run(action) {
        Outcome::Done => true,
        Outcome::Unhandled => false,
        Outcome::Quit => {
            tx.quit();
            true
        }
        Outcome::Copy(text) => {
            tx.copy(text);
            true
        }
        Outcome::CloseGroup(id) => {
            s.ask_close_group(id, tx);
            true
        }
        Outcome::Paste => {
            tx.read_clipboard(|s: &mut State, content, _| {
                let tab = s.tabs[s.active].focused_mut();
                if tab.find.is_some() {
                    find::type_text(tab, content.text());
                } else if let Some(git) = &mut tab.git {
                    git.type_text(content.text());
                } else if let Some(term) = &tab.term
                    && !content.text().is_empty()
                {
                    tab.selection = None;
                    term.paste(content.text().to_owned());
                }
            });
            true
        }
    }
}

/// Dead keys and other compositions: the preedit is drawn at the cursor, the commit is typed.
fn on_ime(s: &mut State, ev: &Ime, _: &mut Tx) -> bool {
    let tab = s.tabs[s.active].focused_mut();
    match ev {
        Ime::Preedit(text, ..) => tab.preedit.clone_from(text),
        Ime::Commit(text) => {
            tab.preedit.clear();
            if let Some(picker) = &mut s.picker {
                picker.type_text(text);
            } else if tab.find.is_some() {
                find::type_text(tab, text);
            } else if let Some(git) = &mut tab.git {
                git.type_text(text);
            } else if let Some(term) = &tab.term {
                term.text(text.clone());
            }
        }
        Ime::Disabled => tab.preedit.clear(),
        _ => return false,
    }
    true
}

/// The input method's caret on the cursor cell, with the composition so far. Left Option is Meta
/// there; right Option keeps the layout's characters and dead keys.
fn caret(tab: &Pane, origin: (f32, f32), surface: Rgb) -> El {
    let x = origin.0 + f32::from(tab.cursor.0) * cell_w();
    let y = origin.1 + f32::from(tab.cursor.1) * cell_h();
    let cols = tab.preedit.chars().count() as f32;
    let mut caret = rune::col()
        .key("ime-caret")
        .anchored_rect([x, y, 0.0, cell_h()], Side::Right, Align::Start, 0.0)
        .size((cols * cell_w()).max(1.0), cell_h())
        .ime_cursor()
        .ime_option_as_alt_mode(OptionAsAlt::Left)
        .ime_purpose(ImePurpose::Terminal);
    if !tab.preedit.is_empty() {
        let underline = rune::el().size(cols * cell_w(), 1.0).fill(color(p().fg));
        caret = caret
            .fill(color(surface))
            .child(rune::text(tab.preedit.as_str()).font(style()).color(color(p().fg)))
            .child(underline);
    }
    caret
}

/// The cell under a point in the grid's own points, clamped to the screen.
fn cell_at(tab: &Pane, x: f32, y: f32) -> Point {
    let col = (x / cell_w()).max(0.0) as u16;
    let row = (y / cell_h()).max(0.0) as u16;
    let last_row = (tab.rows.len() as u16).saturating_sub(1);
    (col.min(tab.cols.saturating_sub(1)), row.min(last_row))
}

/// Whether a press goes to the app as a mouse report: only while the app asked for reports,
/// and never with Shift held, which always selects locally.
fn reports_to_app(shift: bool, tracking: bool) -> bool {
    tracking && !shift
}

/// A press and drag on the grid, in the grid's own points: reported to the app when it asked
/// for mouse reports and Shift is up, otherwise a selection by cells, words (double click) or
/// lines (triple click).
fn on_drag(tab: &mut Pane, d: &Drag) {
    let at = cell_at(tab, d.x, d.y);
    let mods = d.press_mods();
    if d.phase == Phase::Down && mods.cmd {
        tab.pointer = Some(at);
        if let Some((_, link)) = tab.hovered() {
            tab.selection = None;
            tab.reporting = false;
            links::open(&link.uri);
            return;
        }
    }
    if d.phase == Phase::Down {
        tab.reporting = reports_to_app(mods.shift, tab.term.as_ref().is_some_and(Handle::mouse_tracking));
        tab.selection = (!tab.reporting).then(|| Selection::new(at, Unit::from_clicks(d.clicks)));
    }
    if tab.reporting {
        let action = match d.phase {
            Phase::Down => MouseAction::Press,
            Phase::Move => MouseAction::Motion,
            _ => MouseAction::Release,
        };
        let mut vmods = VMods::empty();
        vmods.set(VMods::CTRL, mods.ctrl);
        vmods.set(VMods::ALT, mods.alt);
        if let Some(term) = &tab.term {
            term.mouse(MouseInput {
                action,
                button: Some(MouseButton::Left),
                x: d.x,
                y: d.y,
                mods: vmods,
            });
        }
        return;
    }
    let Some(sel) = &mut tab.selection else { return };
    sel.head = at;
    // A click that slid over a cell or two of empty screen would otherwise leave a lone
    // highlighted square with nothing to copy.
    if d.phase != Phase::Down && d.phase != Phase::Move && (sel.is_empty() || blank(sel, &tab.lines)) {
        tab.selection = None;
    }
}

/// Whether `sel` covers only blank cells.
fn blank(sel: &Selection, lines: &[Vec<char>]) -> bool {
    sel.text_with(lines, |_, _| None).trim().is_empty()
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    cx.set_titlebar(chrome::titlebar_for(s));
    let tab = &s.tabs[s.active];
    let insets = s.insets();
    // Captions mark the focused pane; without them, the others dim.
    let captions = s.captions_shown();
    theme::set_captions(captions);
    let area = body_area(cx.window_size(), insets);
    tab.fit(area, cx.env().scale);
    let (rects, dividers) = tab.layout.layout(area);
    let surface = s.surface();
    let focus = tab.layout.focus;
    let dim = !captions && rects.len() > 1;
    let shown: Vec<panes::PaneId> = tab
        .layout
        .all()
        .into_iter()
        .filter(|&id| tab.layout.hidden != Some(id))
        .collect();
    let mut body = rune::el()
        .key("body")
        .w_full()
        .grow(1.0)
        .clip_rounded(0.0)
        .fill(backdrop(surface));
    let mut bars = Vec::new();
    let mut focus_rect = area;
    for &(id, rect) in &rects {
        let Some(pane) = tab.pane(id) else { continue };
        let inner = if captions {
            let at = shown.iter().position(|&p| p == id).map_or(1, |i| i + 1);
            body = body.child(chrome::caption::view(pane, rect, at, shown.len(), id == focus));
            let h = theme::CAPTION_H;
            [rect[0], rect[1] + h, rect[2], (rect[3] - h).max(0.0)]
        } else {
            rect
        };
        if id == focus {
            focus_rect = inner;
        }
        let dim = (dim && id != focus).then_some(surface);
        body = body.child(match pane.kind {
            panes::PaneKind::Tool(Tool::GitView) => match &pane.git {
                Some(git) => gitview::view(git, id, inner, dim),
                None => pane_view(pane, inner, dim),
            },
            panes::PaneKind::Tool(Tool::Docker) => docker::view::view(&s.docker, id, inner, dim),
            panes::PaneKind::Tool(tool) if tool.native() => sysmon::view::view(s, id, inner, dim),
            _ => pane_view(pane, inner, dim),
        });
        bars.extend(scrollbar(pane, grid_origin(insets, inner)));
    }
    for d in dividers {
        body = body.children(divider(d));
    }
    let pane = tab.focused();
    let origin = grid_origin(insets, focus_rect);
    let w = f32::from(pane.cols) * cell_w();
    // Each part of the window fills its own background, so a translucent window shows the
    // desktop through all of them evenly; the text over them stays opaque.
    col()
        .key("root")
        .w_full()
        .h_full()
        .children(vibrancy())
        .child(chrome::view(s, cx, body))
        .child(caret(pane, origin, surface))
        .children(find::view(pane, origin, w))
        .children(copymode::view(pane, origin, w))
        .children(quick::view(pane, origin))
        .children(chrome::passwords::prompt_hint(s, pane, origin))
        .children(bars)
        .children(chrome::hover_card(s))
        .children(
            s.picker
                .as_ref()
                .map(|p| picker::view(p, cx.window_size(), chrome::left(s.sidebar)))
                .into_iter()
                .flatten(),
        )
        .children(chrome::settings::view(s))
        .children(chrome::help::view(s))
        .children(notice(s, cx.window_size()))
}

/// How long a notice stays.
const NOTICE_FOR: Duration = Duration::from_secs(8);

/// The notice at the bottom of the window, if any; a click dismisses it.
fn notice(s: &State, (w, h): (f32, f32)) -> Option<El> {
    let (message, _) = s.notice.as_ref()?;
    let card_w = (w - 24.0).clamp(0.0, 520.0);
    Some(
        rune::row()
            .key("notice")
            .absolute((w - card_w) / 2.0, h - 56.0)
            .w(card_w)
            .min_h(32.0)
            .px(12.0)
            .py(8.0)
            .radius(8.0)
            .center_y()
            .fill(color(p().bar))
            .border(1.0, color(p().line))
            .role("status")
            .on_press(|s: &mut State, _: &mut Tx| s.notice = None)
            .child(
                rune::text(message.clone())
                    .font(chrome::ui(12.0, 400.0))
                    .color(color(p().fg))
                    .max_lines(2)
                    .shrink(),
            ),
    )
}

/// A blur of the desktop behind the window while it is translucent, as WezTerm's
/// `macos_window_background_blur`.
fn vibrancy() -> Option<El> {
    (theme::opacity() < 1.0).then(|| {
        rune::el()
            .key("vibrancy")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .system_material_with(SystemMaterial::Backdrop, MaterialParams::new().blur(BLUR))
    })
}

/// Where the grid of a pane laid out at `rect` in the body sits in the window.
fn grid_origin(insets: chrome::Insets, rect: Rect) -> (f32, f32) {
    (
        insets.left + rect[0] + panes::PAD_X,
        insets.top + rect[1] + panes::PAD_Y,
    )
}

/// A pane at `rect` in the body (under its caption): its grid inside the padding, dimmed to
/// 85% with `dim` over it while captions are off and another pane has focus. A press focuses it.
fn pane_view(pane: &Pane, rect: Rect, dim: Option<Rgb>) -> El {
    let id = pane.id;
    let (w, h) = (f32::from(pane.cols) * cell_w(), pane.rows.len() as f32 * cell_h());
    let screen = grid(pane.cols, cell_w(), cell_h(), pane.visible_rows())
        .key(format!("grid-{id}"))
        .size(w, h)
        .cursor(if pane.hovered().is_some() {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .on_drag(move |s: &mut State, d: &mut Drag, _: &mut Tx| {
            let tab = &mut s.tabs[s.active];
            if d.phase == Phase::Down {
                tab.layout.focus = id;
            }
            if let Some(pane) = tab.pane_mut(id) {
                on_drag(pane, d);
            }
        })
        .on_pointer_move_local(move |s: &mut State, p, tx: &mut Tx| {
            let Some(pane) = s.tabs[s.active].pane_mut(id) else {
                return;
            };
            let pointer = tx.mods().cmd.then(|| cell_at(pane, p.x, p.y));
            if pointer != pane.pointer {
                pane.pointer = pointer;
            } else {
                tx.live_only();
            }
        })
        .on_hover_change(move |s: &mut State, inside, _: &mut Tx| {
            if !inside && let Some(pane) = s.tabs[s.active].pane_mut(id) {
                pane.pointer = None;
            }
        })
        .on_wheel(move |s: &mut State, ev: WheelEvent, _: &mut Tx| {
            s.tabs[s.active]
                .pane_mut(id)
                .is_some_and(|p| p.wheel(ev.dy, ev.x, ev.y))
        });
    let el = rune::el()
        .key(format!("pane-{id}"))
        .absolute(rect[0], rect[1])
        .size(rect[2], rect[3])
        .px(panes::PAD_X)
        .py(panes::PAD_Y)
        .clip_rounded(0.0)
        .child(screen)
        .children(gutter::view(pane));
    match dim {
        Some(surface) => el.child(
            rune::el()
                .key(format!("dim-{id}"))
                .absolute(0.0, 0.0)
                .size(rect[2], rect[3])
                .fill(color(surface).alpha(0.15)),
        ),
        None => el,
    }
}

/// Half the width of the band around a divider that a drag grabs.
const GRAB: f32 = 3.0;

/// The line between two panes, and the wider band over it that a drag moves.
fn divider(d: panes::Divider) -> [El; 2] {
    let name: String = d.path.iter().map(|&b| if b { '1' } else { '0' }).collect();
    let [x, y, w, h] = d.rect;
    let line = rune::el()
        .key(format!("divider-{name}"))
        .absolute(x, y)
        .size(w, h)
        .fill(color(p().line2));
    let (band, cursor) = match d.split {
        Split::Right => ([x - GRAB, y, w + 2.0 * GRAB, h], Cursor::ResizeColumn),
        Split::Down => ([x, y - GRAB, w, h + 2.0 * GRAB], Cursor::ResizeRow),
    };
    let (path, room, split) = (d.path, d.room.max(1.0), d.split);
    let grab = rune::el()
        .key(format!("divider-grab-{name}"))
        .absolute(band[0], band[1])
        .size(band[2], band[3])
        .cursor(cursor)
        .on_drag(move |s: &mut State, g: &mut Drag, _: &mut Tx| {
            let layout = &mut s.tabs[s.active].layout;
            if g.phase == Phase::Down {
                g.data = layout.ratio(&path).unwrap_or(0.5);
            }
            let travel = match split {
                Split::Right => g.dx,
                Split::Down => g.dy,
            };
            layout.set_ratio(&path, g.data + travel / room);
        });
    [line, grab]
}

/// A thin thumb along a pane's right edge showing where its screen is in the scrollback, while
/// it is scrolled back; `origin` is where the pane's grid sits in the window.
fn scrollbar(pane: &Pane, origin: (f32, f32)) -> Option<El> {
    let v = pane.viewport;
    if v.at_bottom() || v.total == 0 {
        return None;
    }
    let h = pane.rows.len() as f32 * cell_h();
    let len = (h * v.len as f32 / v.total as f32).max(12.0);
    let y = (h - len) * v.offset as f32 / (v.total - v.len).max(1) as f32;
    let x = origin.0 + f32::from(pane.cols) * cell_w() + panes::PAD_X - 4.0;
    Some(
        rune::el()
            .key(format!("scrollbar-{}", pane.id))
            .anchored_rect([x, origin.1 + y, 0.0, 0.0], Side::Right, Align::Start, 0.0)
            .size(3.0, len)
            .radius(1.5)
            .fill(color(p().fg).alpha(0.35)),
    )
}

/// The app's name, as the window and the menu bar show it.
const APP_NAME: &str = "Lena";

fn main() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some(mux::SUBCOMMAND) {
        let path = args.next().map_or_else(mux::socket_path, PathBuf::from);
        mux::server::main(path);
        return;
    }
    if std::env::args().any(|a| a == "--bench") {
        bench::run();
        return;
    }
    bundle::adopt_login_env();
    let spec = AppSpec {
        fonts: bundle::fonts(FONTS),
        families: (theme::FAMILY, theme::Font::JetBrainsMono.families()),
        #[cfg(feature = "tooling")]
        scenes: scenes::SCENES,
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new(APP_NAME, SIZE, init, view)
    };
    App::new(spec)
        .titlebar(chrome::titlebar())
        .transparent(true)
        .on_ime(on_ime)
        .on_close(on_close)
        .settle_ready(Duration::from_secs(5), |s: &State| {
            s.tabs[s.active]
                .panes
                .iter()
                .all(|p| p.term.as_ref().is_none_or(|t| t.is_quiet(QUIET)))
        })
        .run();
}

#[cfg(test)]
mod tests;
