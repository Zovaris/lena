//! User settings in `$XDG_CONFIG_HOME/terminal/config` (or `~/.config/lena/config`): one
//! `key = value` per line; lines starting with `#` are comments. Read at startup; the settings
//! modal writes back only the keys it changes, so comments, order and keys this version does not
//! know are kept.
//!
//! - `layout = terminal-only | minimal | balanced | full`: only the terminal, tabs on top only
//!   with no status bar, the sidebar with the status bar (default), or that plus the context
//!   panel on the right.
//! - `context-panel = on` shows the context panel whatever the layout; it follows the layout
//!   (on only for `full`) unless set.
//! - `theme = graphite | rose-pine | ayu` colors the chrome and the terminal, in the palette
//!   `appearance = system | light | dark` picks: `system` (default) follows macOS and switches
//!   with it. The older `theme = graphite-light` still reads as Graphite with `appearance = light`
//!   (unless `appearance` is set), and `<theme>-light` or `<theme>-dark` work the same way.
//! - `language = system | en | es`: the language of the chrome; `system` (default) takes the
//!   first of macOS's preferred languages the app has, else English.
//! - `font-family = Menlo` is the terminal's font, any installed family by name (the settings
//!   list the monospaced ones); JetBrains Mono (default) is bundled, and stands in for a family
//!   that is not installed. `font-size = 13` (9 to 24 points). The older
//!   `font = jetbrains-mono | menlo | sf-mono` still reads, unless `font-family` is set.
//! - `ligatures = off` draws `->`, `!=` and the like as separate characters; on by default.
//! - `status-bar = off` hides the status bar; `group-tabs = off` lists the sidebar's tabs in
//!   order without project groups; `pane-captions = on` shows a row over each split pane
//!   (off by default: the panes without focus dim instead).
//! - `hide-window-buttons = off` keeps the window buttons in Terminal only; on (default), they
//!   hide until the pointer reaches the top-left corner.
//! - `translucent-chrome = on` shows a blur of the desktop behind the sidebar and the bars
//!   (off by default).
//! - `opacity = 0.9` is how opaque the window background is, from 0.5 to 1 (1, opaque, by
//!   default); text stays opaque.
//! - `blur = off` shows the desktop behind a translucent window sharp rather than blurred (on by
//!   default; it does nothing while the window is opaque).
//! - `show-ip = off` masks the IP addresses in the status bar.
//! - `status-ssh`, `status-folder`, `status-git`, `status-changes`, `status-pr`,
//!   `status-command`, `status-agent`, `status-docker`, `status-network`, `status-local-ip`,
//!   `status-tailscale-ip`, `status-cpu`, `status-memory`, `status-disk`, `status-battery`,
//!   `status-clock`: `on` or `off` shows or hides that part of the status bar; all but
//!   `status-network` and `status-disk` show by default. The Minimal layout keeps only the SSH
//!   host, folder, branch, a waiting agent and the clock.
//! - `system-layout = strip | rail`: the system monitor's readings in a strip over the process
//!   table (default) or a rail beside it.
//! - `ssh-tint = #3a3034` tints the window while the active tab is on SSH; `off` keeps the
//!   normal background, `theme` (default) takes the theme's tint.
//! - `scrollback = 10000` is how many lines of history each pane keeps; `0` keeps none. A change
//!   applies to tabs opened after it. Config file only, like `issue-url` and `keybind`: the
//!   settings window has no control for them and never rewrites them.
//! - `shell-integration = off` starts zsh untouched, without the prompt and command marks the
//!   app injects through `ZDOTDIR`; on by default. A change applies to panes opened after it.
//! - `persist-sessions = on` keeps shells in a session server so they outlive the window:
//!   quitting detaches and the next launch restores the tabs and splits attached to them (see
//!   `docs/multiplexer.md`). Off by default for now; read at launch.
//! - `issue-url = https://linear.app/<workspace>/issue/{id}` makes issue ids such as `ABC-123`
//!   links that open there, `{id}` standing for the id; empty (default), they are plain text.
//!   GitHub references such as `owner/repo#123` are links either way.
//! - `update-check = off` stops the once-a-day check for a newer release at launch; on by
//!   default. "Check for updates" still checks when asked.
//! - `notifications = off | in-app | all`: where a long command that finished, an agent waiting
//!   for you or a program's own notification shows when its pane is out of sight: nowhere, as a
//!   toast in the window, or (default) as a toast while the window has focus and in macOS's
//!   Notification Center while it does not.
//! - `sounds = off` silences the short sounds that come with them; on by default.
//! - `long-command = 10` is how many seconds a command must run for its end to be worth a
//!   notification, from 1 to 3600 (10 by default).
//! - `keybind = <chord> = <action>` binds a shortcut, `keybind = <chord> = none` frees one; one
//!   line per binding, read at launch (see `docs/keybindings.md` and `keymap.rs`).

use crate::i18n::Language;
use crate::keymap::{self, Keybind};
use crate::theme::{self, Appearance, Rgb, Theme};

mod file;
mod key;

pub use file::{path, save};
pub use key::Key;

/// Rows of history a tab keeps unless the config says otherwise.
pub const DEFAULT_SCROLLBACK: usize = 10_000;

/// The most rows of history a tab may keep, so a typo cannot exhaust memory.
const MAX_SCROLLBACK: usize = 1_000_000;

/// Window opacity unless the config says otherwise.
pub const DEFAULT_OPACITY: f32 = 1.0;

/// How much chrome the window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    /// Only the terminal: no sidebar, tabs, captions or status bar, and the window buttons
    /// hidden until the pointer reaches the top-left corner.
    TerminalOnly,
    /// Tabs on top, no sidebar and a short status bar. New configs start here.
    #[default]
    Minimal,
    /// The sidebar and the status bar.
    Balanced,
    /// Balanced, with the context panel on the right and the status bar's extra readings (both
    /// IP addresses and the date).
    Full,
}

impl Layout {
    pub const ALL: [Layout; 4] = [Layout::TerminalOnly, Layout::Minimal, Layout::Balanced, Layout::Full];

    pub fn key(self) -> &'static str {
        match self {
            Layout::TerminalOnly => "terminal-only",
            Layout::Minimal => "minimal",
            Layout::Balanced => "balanced",
            Layout::Full => "full",
        }
    }

    pub fn from_key(key: &str) -> Option<Layout> {
        Layout::ALL.into_iter().find(|l| l.key() == key)
    }
}

/// The parts of the status bar, in the bar's order, each with its own switch
/// (`status-<name> = on | off`). The first six follow the focused pane and sit on the left; the
/// rest describe this Mac and sit on the right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Ssh,
    Folder,
    Branch,
    Changes,
    PullRequest,
    Command,
    Agent,
    Docker,
    Network,
    LocalIp,
    TailscaleIp,
    Cpu,
    Memory,
    Disk,
    Battery,
    Clock,
}

impl Item {
    pub const ALL: [Item; 16] = [
        Item::Ssh,
        Item::Folder,
        Item::Branch,
        Item::Changes,
        Item::PullRequest,
        Item::Command,
        Item::Agent,
        Item::Docker,
        Item::Network,
        Item::LocalIp,
        Item::TailscaleIp,
        Item::Cpu,
        Item::Memory,
        Item::Disk,
        Item::Battery,
        Item::Clock,
    ];

    /// The parts the Minimal layout keeps: where the pane is, an agent waiting, and the clock.
    pub const MINIMAL: [Item; 5] = [Item::Ssh, Item::Folder, Item::Branch, Item::Agent, Item::Clock];

    /// Its config key.
    pub fn key(self) -> &'static str {
        match self {
            Item::Ssh => "status-ssh",
            Item::Folder => "status-folder",
            Item::Branch => "status-git",
            Item::Changes => "status-changes",
            Item::PullRequest => "status-pr",
            Item::Command => "status-command",
            Item::Agent => "status-agent",
            Item::Docker => "status-docker",
            Item::Network => "status-network",
            Item::LocalIp => "status-local-ip",
            Item::TailscaleIp => "status-tailscale-ip",
            Item::Cpu => "status-cpu",
            Item::Memory => "status-memory",
            Item::Disk => "status-disk",
            Item::Battery => "status-battery",
            Item::Clock => "status-clock",
        }
    }

    /// Its name in the settings, and when it shows.
    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            Item::Ssh => (crate::t!("settings.item.ssh"), crate::t!("settings.item.ssh.about")),
            Item::Folder => (
                crate::t!("settings.item.folder"),
                crate::t!("settings.item.folder.about"),
            ),
            Item::Branch => (
                crate::t!("settings.item.branch"),
                crate::t!("settings.item.branch.about"),
            ),
            Item::Changes => (
                crate::t!("settings.item.changes"),
                crate::t!("settings.item.changes.about"),
            ),
            Item::PullRequest => (
                crate::t!("settings.item.pull-request"),
                crate::t!("settings.item.pull-request.about"),
            ),
            Item::Command => (
                crate::t!("settings.item.command"),
                crate::t!("settings.item.command.about"),
            ),
            Item::Agent => (crate::t!("settings.item.agent"), crate::t!("settings.item.agent.about")),
            Item::Docker => (
                crate::t!("settings.item.docker"),
                crate::t!("settings.item.docker.about"),
            ),
            Item::Network => (
                crate::t!("settings.item.network"),
                crate::t!("settings.item.network.about"),
            ),
            Item::LocalIp => (
                crate::t!("settings.item.local-ip"),
                crate::t!("settings.item.local-ip.about"),
            ),
            Item::TailscaleIp => (
                crate::t!("settings.item.tailscale-ip"),
                crate::t!("settings.item.tailscale-ip.about"),
            ),
            Item::Cpu => (crate::t!("settings.item.cpu"), crate::t!("settings.item.cpu.about")),
            Item::Memory => (
                crate::t!("settings.item.memory"),
                crate::t!("settings.item.memory.about"),
            ),
            Item::Disk => (crate::t!("settings.item.disk"), crate::t!("settings.item.disk.about")),
            Item::Battery => (
                crate::t!("settings.item.battery"),
                crate::t!("settings.item.battery.about"),
            ),
            Item::Clock => (crate::t!("settings.item.clock"), crate::t!("settings.item.clock.about")),
        }
    }

    /// Whether it describes the focused pane (left) rather than this Mac (right).
    pub fn left(self) -> bool {
        matches!(
            self,
            Item::Ssh | Item::Folder | Item::Branch | Item::Changes | Item::PullRequest | Item::Command
        )
    }

    /// When it leaves a bar too narrow for everything: 1 leaves first; `None` stays.
    pub fn rank(self) -> Option<u8> {
        Some(match self {
            Item::Network => 1,
            Item::Disk => 2,
            Item::LocalIp => 3,
            Item::TailscaleIp => 4,
            Item::Battery => 5,
            Item::Memory => 6,
            Item::Cpu => 7,
            Item::Docker => 8,
            Item::PullRequest => 9,
            Item::Folder => 10,
            Item::Changes => 11,
            Item::Ssh | Item::Branch | Item::Command | Item::Agent | Item::Clock => return None,
        })
    }

    /// Whether it shows until switched off; the network rate and the disk start off.
    fn default_on(self) -> bool {
        !matches!(self, Item::Network | Item::Disk)
    }

    fn bit(self) -> u16 {
        1 << Item::ALL.iter().position(|i| *i == self).unwrap_or(0)
    }
}

/// Which parts of the status bar show; all but the network rate and the disk by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Items(u16);

impl Default for Items {
    fn default() -> Self {
        Items(
            Item::ALL
                .into_iter()
                .filter(|i| i.default_on())
                .fold(0, |bits, i| bits | i.bit()),
        )
    }
}

impl Items {
    /// Every part on.
    #[cfg(any(test, feature = "tooling"))]
    pub const ALL: Items = Items(u16::MAX);

    pub fn shows(self, item: Item) -> bool {
        self.0 & item.bit() != 0
    }

    pub fn set(&mut self, item: Item, on: bool) {
        if on {
            self.0 |= item.bit();
        } else {
            self.0 &= !item.bit();
        }
    }

    /// Only the parts both show.
    pub fn and(self, other: Items) -> Items {
        Items(self.0 & other.0)
    }

    /// The Minimal layout's parts.
    pub fn minimal() -> Items {
        Items(Item::MINIMAL.into_iter().fold(0, |bits, i| bits | i.bit()))
    }
}

/// How the system monitor lays out its readings: a strip of four columns over the process
/// table, or a rail down its left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SystemLayout {
    #[default]
    Strip,
    Rail,
}

impl SystemLayout {
    pub fn key(self) -> &'static str {
        match self {
            SystemLayout::Strip => "strip",
            SystemLayout::Rail => "rail",
        }
    }
}

/// Where notifications go when their pane is out of sight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Notify {
    Off,
    /// A toast in the window, whether or not it has focus.
    InApp,
    /// A toast while the window has focus, Notification Center while it does not.
    #[default]
    All,
}

impl Notify {
    pub const ALL: [Notify; 3] = [Notify::Off, Notify::InApp, Notify::All];

    pub fn key(self) -> &'static str {
        match self {
            Notify::Off => "off",
            Notify::InApp => "in-app",
            Notify::All => "all",
        }
    }

    pub fn from_key(key: &str) -> Option<Notify> {
        Notify::ALL.into_iter().find(|n| n.key() == key)
    }

    /// Its name in the settings.
    pub fn label(self) -> &'static str {
        match self {
            Notify::Off => crate::t!("settings.notify.off"),
            Notify::InApp => crate::t!("settings.notify.in-app"),
            Notify::All => crate::t!("settings.notify.all"),
        }
    }
}

/// Seconds a command must run for its end to notify, unless the config says otherwise.
pub const DEFAULT_LONG_COMMAND: u16 = 10;

/// The thresholds the settings page offers, in seconds.
pub const LONG_COMMANDS: [u16; 3] = [5, 10, 30];

/// The SSH tint: the theme's, none, or a color of the user's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tint {
    #[default]
    Theme,
    Off,
    Color(Rgb),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub layout: Layout,
    pub theme: Theme,
    /// Whether the theme's light or dark palette shows, or the system's.
    pub appearance: Appearance,
    /// The language of the chrome.
    pub language: Language,
    /// The terminal's font family.
    pub font_family: String,
    /// Font size in points.
    pub font_size: f32,
    /// Whether the grid draws ligatures.
    pub ligatures: bool,
    pub status_bar: bool,
    /// The parts of the status bar that show.
    pub status_items: Items,
    /// Whether the context panel shows on the right.
    pub context_panel: bool,
    /// Whether the sidebar groups tabs by project.
    pub group_tabs: bool,
    /// Whether each pane has a caption with its program, folder and position.
    pub pane_captions: bool,
    /// Whether Terminal only hides the window buttons until the pointer reaches them.
    pub hide_window_buttons: bool,
    /// Whether the chrome shows a blur of the desktop behind it.
    pub translucent_chrome: bool,
    /// How opaque the window background is, from 0.5 to 1.
    pub opacity: f32,
    /// Whether the desktop behind a translucent window is blurred.
    pub blur: bool,
    /// Whether the status bar shows IP addresses rather than a mask.
    pub show_ip: bool,
    /// How the system monitor lays out its readings.
    pub system_layout: SystemLayout,
    /// Background while the active tab is on SSH.
    pub ssh_tint: Tint,
    /// Rows of history each tab keeps.
    pub scrollback: usize,
    /// Whether a login zsh starts with the app's prompt and command marks.
    pub shell_integration: bool,
    /// Whether shells run in the session server and outlive the window.
    pub persist_sessions: bool,
    /// Where issue ids open, with `{id}` for the id; `None` leaves them unlinked.
    pub issue_url: Option<String>,
    /// Whether the app looks for a newer release at launch, at most once a day.
    pub update_check: bool,
    /// Where notifications go.
    pub notify: Notify,
    /// Whether notifications play a sound.
    pub sounds: bool,
    /// Seconds a command must run for its end to notify.
    pub long_command: u16,
    /// The `keybind` lines, in order.
    pub keybinds: Vec<Keybind>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            layout: Layout::Minimal,
            theme: Theme::Graphite,
            appearance: Appearance::System,
            language: Language::System,
            font_family: theme::FAMILY.to_string(),
            font_size: theme::DEFAULT_SIZE,
            ligatures: true,
            status_bar: true,
            status_items: Items::default(),
            context_panel: false,
            group_tabs: true,
            pane_captions: false,
            hide_window_buttons: true,
            translucent_chrome: false,
            opacity: DEFAULT_OPACITY,
            blur: true,
            show_ip: true,
            system_layout: SystemLayout::Strip,
            ssh_tint: Tint::Theme,
            scrollback: DEFAULT_SCROLLBACK,
            shell_integration: true,
            persist_sessions: false,
            issue_url: None,
            update_check: true,
            notify: Notify::All,
            sounds: true,
            long_command: DEFAULT_LONG_COMMAND,
            keybinds: Vec::new(),
        }
    }
}

impl Settings {
    /// The user's settings, or the defaults when there is no config file.
    pub fn load() -> Self {
        let Some(path) = path() else {
            return Self::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text, |line, msg| {
                eprintln!("lena: {}:{line}: {msg}", path.display());
            }),
            Err(_) => Self::default(),
        }
    }

    /// Settings from config `text`; `warn` gets the line number and reason of each line it skips.
    pub fn parse(text: &str, mut warn: impl FnMut(usize, &str)) -> Self {
        let mut s = Self::default();
        let mut context_panel = None;
        let (mut appearance, mut implied) = (None, None);
        let (mut family, mut legacy_font) = (None, None);
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                warn(n + 1, "expected `key = value`");
                continue;
            };
            let mut bad = |what: &str| warn(n + 1, &format!("{} takes {what}", key.trim()));
            let on_off = |v: &str, slot: &mut bool, bad: &mut dyn FnMut(&str)| match flag(v) {
                Some(on) => *slot = on,
                None => bad("`on` or `off`"),
            };
            match (Key::from_str(key.trim()), value.trim()) {
                (Some(Key::SshTint), "off" | "none" | "false") => s.ssh_tint = Tint::Off,
                (Some(Key::SshTint), "theme") => s.ssh_tint = Tint::Theme,
                (Some(Key::SshTint), value) => match hex(value) {
                    Some(c) => s.ssh_tint = Tint::Color(c),
                    None => bad("a #rrggbb color, `theme` or `off`"),
                },
                (Some(Key::Ligatures), v) => on_off(v, &mut s.ligatures, &mut bad),
                (Some(Key::StatusBar), v) => on_off(v, &mut s.status_bar, &mut bad),
                (Some(Key::GroupTabs), v) => on_off(v, &mut s.group_tabs, &mut bad),
                (Some(Key::PaneCaptions), v) => on_off(v, &mut s.pane_captions, &mut bad),
                (Some(Key::HideWindowButtons), v) => on_off(v, &mut s.hide_window_buttons, &mut bad),
                (Some(Key::TranslucentChrome), v) => on_off(v, &mut s.translucent_chrome, &mut bad),
                (Some(Key::ShowIp), v) => on_off(v, &mut s.show_ip, &mut bad),
                (Some(Key::ShellIntegration), v) => on_off(v, &mut s.shell_integration, &mut bad),
                (Some(Key::PersistSessions), v) => on_off(v, &mut s.persist_sessions, &mut bad),
                (Some(Key::UpdateCheck), v) => on_off(v, &mut s.update_check, &mut bad),
                (Some(Key::Blur), v) => on_off(v, &mut s.blur, &mut bad),
                (Some(Key::Sounds), v) => on_off(v, &mut s.sounds, &mut bad),
                (Some(Key::Notifications), v) => match Notify::from_key(v) {
                    Some(n) => s.notify = n,
                    None => bad("`off`, `in-app` or `all`"),
                },
                (Some(Key::LongCommand), v) => match v.trim_end_matches('s').trim().parse::<u16>() {
                    Ok(secs) if (1..=3600).contains(&secs) => s.long_command = secs,
                    _ => bad("a number of seconds from 1 to 3600"),
                },
                (Some(Key::IssueUrl), "") => s.issue_url = None,
                (Some(Key::IssueUrl), v) => {
                    if v.contains(crate::links::ID) && (v.starts_with("https://") || v.starts_with("http://")) {
                        s.issue_url = Some(v.to_string());
                    } else {
                        bad("an http(s) URL with `{id}` in it, or nothing");
                    }
                }
                (Some(Key::Keybind), v) => match keymap::parse_line(v) {
                    Ok(bind) => s.keybinds.push(bind),
                    Err(e) => warn(n + 1, &e),
                },
                (Some(Key::ContextPanel), v) => match flag(v) {
                    Some(on) => context_panel = Some(on),
                    None => bad("`on` or `off`"),
                },
                (Some(Key::Scrollback), value) => match value.replace('_', "").parse::<usize>() {
                    Ok(rows) if rows <= MAX_SCROLLBACK => s.scrollback = rows,
                    _ => bad("a number of rows from 0 to 1000000"),
                },
                (Some(Key::SystemLayout), "strip") => s.system_layout = SystemLayout::Strip,
                (Some(Key::SystemLayout), "rail") => s.system_layout = SystemLayout::Rail,
                (Some(Key::SystemLayout), _) => bad("`strip` or `rail`"),
                (Some(Key::Layout), v) => match Layout::from_key(v) {
                    Some(l) => s.layout = l,
                    None => bad("`terminal-only`, `minimal`, `balanced` or `full`"),
                },
                (Some(Key::Theme), v) => match Theme::parse(v) {
                    Some((t, light)) => {
                        s.theme = t;
                        implied = light.map(|l| if l { Appearance::Light } else { Appearance::Dark });
                    }
                    None => bad("`graphite`, `rose-pine` or `ayu`"),
                },
                (Some(Key::Appearance), v) => match Appearance::from_key(v) {
                    Some(a) => appearance = Some(a),
                    None => bad("`system`, `light` or `dark`"),
                },
                (Some(Key::Language), v) => match Language::from_key(v) {
                    Some(l) => s.language = l,
                    None => bad("`system`, `en` or `es`"),
                },
                (Some(Key::Font), v) => match theme::legacy_font(v) {
                    Some(f) => legacy_font = Some(f),
                    None => bad("`jetbrains-mono`, `menlo` or `sf-mono`"),
                },
                (Some(Key::FontFamily), "") => bad("a font family's name"),
                (Some(Key::FontFamily), v) => family = Some(v.trim_matches('"').to_string()),
                (Some(Key::FontSize), v) => match v.parse::<f32>() {
                    Ok(pt) if (theme::MIN_SIZE..=theme::MAX_SIZE).contains(&pt) => s.font_size = pt,
                    _ => bad("a size in points from 9 to 24"),
                },
                (Some(Key::Opacity), v) => match v.parse::<f32>() {
                    Ok(o) if (0.5..=1.0).contains(&o) => s.opacity = o,
                    _ => bad("a number from 0.5 to 1"),
                },
                (Some(Key::Status(item)), v) => match flag(v) {
                    Some(on) => s.status_items.set(item, on),
                    None => bad("`on` or `off`"),
                },
                (None, _) => warn(n + 1, &format!("unknown setting `{}`", key.trim())),
            }
        }
        s.context_panel = context_panel.unwrap_or(s.layout == Layout::Full);
        s.appearance = appearance.or(implied).unwrap_or_default();
        if let Some(f) = family.or(legacy_font.map(str::to_string)) {
            s.font_family = f;
        }
        s
    }

    /// The parts of the status bar that show in this layout: Minimal keeps only its own.
    pub fn bar_items(&self) -> Items {
        if self.layout == Layout::Minimal {
            self.status_items.and(Items::minimal())
        } else {
            self.status_items
        }
    }

    /// How long a command must run for its end to notify.
    pub fn long_command(&self) -> std::time::Duration {
        std::time::Duration::from_secs(u64::from(self.long_command))
    }

    /// The background while the active tab is on SSH, if any.
    pub fn ssh_tint(&self) -> Option<Rgb> {
        match self.ssh_tint {
            Tint::Theme => Some(theme::p().ssh_tint),
            Tint::Off => None,
            Tint::Color(c) => Some(c),
        }
    }

    /// The config line value of `key`, as this version writes it; `None` for the keys the app
    /// never writes back.
    pub fn value(&self, key: Key) -> Option<String> {
        let on = |b: bool| if b { "on" } else { "off" }.to_string();
        Some(match key {
            Key::Layout => self.layout.key().into(),
            Key::Theme => self.theme.key().into(),
            Key::Appearance => self.appearance.key().into(),
            Key::Language => self.language.key().into(),
            Key::FontFamily => self.font_family.clone(),
            Key::FontSize => plain_number(self.font_size),
            Key::Ligatures => on(self.ligatures),
            Key::StatusBar => on(self.status_bar),
            Key::GroupTabs => on(self.group_tabs),
            Key::PaneCaptions => on(self.pane_captions),
            Key::HideWindowButtons => on(self.hide_window_buttons),
            Key::TranslucentChrome => on(self.translucent_chrome),
            Key::ShowIp => on(self.show_ip),
            Key::ContextPanel => on(self.context_panel),
            Key::ShellIntegration => on(self.shell_integration),
            Key::PersistSessions => on(self.persist_sessions),
            Key::UpdateCheck => on(self.update_check),
            Key::Opacity => plain_number(self.opacity),
            Key::Blur => on(self.blur),
            Key::Sounds => on(self.sounds),
            Key::Notifications => self.notify.key().into(),
            Key::LongCommand => self.long_command.to_string(),
            Key::SystemLayout => self.system_layout.key().into(),
            Key::Status(item) => on(self.status_items.shows(item)),
            Key::SshTint => match self.ssh_tint {
                Tint::Theme => "theme".into(),
                Tint::Off => "off".into(),
                Tint::Color([r, g, b]) => format!("#{r:02x}{g:02x}{b:02x}"),
            },
            // Config-file only: no control in the settings window changes them, and `keybind`
            // is many lines, so the app never rewrites what the user typed.
            Key::Scrollback | Key::IssueUrl | Key::Keybind => return None,
            // The older name of `font-family`, read but no longer written: the font picker
            // writes `font-family`.
            Key::Font => return None,
        })
    }
}

/// A number without trailing zeros: `13`, `0.95`.
fn plain_number(v: f32) -> String {
    let s = format!("{:.2}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn flag(value: &str) -> Option<bool> {
    match value {
        "on" | "true" | "yes" => Some(true),
        "off" | "false" | "no" | "none" => Some(false),
        _ => None,
    }
}

fn hex(value: &str) -> Option<Rgb> {
    let digits = value.strip_prefix('#')?;
    if digits.len() != 6 || !digits.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

#[cfg(test)]
mod tests;
