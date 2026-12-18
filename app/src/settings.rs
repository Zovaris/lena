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
//! - `theme = graphite | graphite-light | rose-pine | ayu` colors the chrome and the terminal.
//! - `font = jetbrains-mono | menlo | sf-mono` and `font-size = 13` (9 to 24 points).
//! - `ligatures = off` draws `->`, `!=` and the like as separate characters; on by default.
//! - `status-bar = off` hides the status bar; `group-tabs = off` lists the sidebar's tabs in
//!   order without project groups; `pane-captions = off` hides the row over each pane (the
//!   panes without focus dim instead).
//! - `hide-window-buttons = off` keeps the window buttons in Terminal only; on (default), they
//!   hide until the pointer reaches the top-left corner.
//! - `translucent-chrome = on` shows a blur of the desktop behind the sidebar and the bars
//!   (off by default).
//! - `opacity = 0.95` is how opaque the window background is, from 0.5 to 1, over a blur of
//!   the desktop; text stays opaque.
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
//! - `scrollback = 10000` is how many rows of history each tab keeps; `0` keeps none. A change
//!   applies to tabs opened after it.
//! - `shell-integration = off` starts zsh untouched, without the prompt and command marks the
//!   app injects through `ZDOTDIR`; on by default. A change applies to panes opened after it.
//! - `persist-sessions = on` keeps shells in a session server so they outlive the window:
//!   quitting detaches and the next launch restores the tabs and splits attached to them (see
//!   `docs/multiplexer.md`). Off by default for now; read at launch.
//! - `issue-url = https://linear.app/<workspace>/issue/{id}` makes issue ids such as `ABC-123`
//!   links that open there, `{id}` standing for the id; empty (default), they are plain text.
//!   GitHub references such as `owner/repo#123` are links either way.
//! - `keybind = <chord> = <action>` binds a shortcut, `keybind = <chord> = none` frees one; one
//!   line per binding, read at launch (see `docs/keybindings.md` and `keymap.rs`).

use std::path::{Path, PathBuf};

use crate::keymap::{self, Keybind};
use crate::theme::{self, Font, Rgb, Theme};

/// Rows of history a tab keeps unless the config says otherwise.
pub const DEFAULT_SCROLLBACK: usize = 10_000;

/// The most rows of history a tab may keep, so a typo cannot exhaust memory.
const MAX_SCROLLBACK: usize = 1_000_000;

/// Window opacity unless the config says otherwise.
pub const DEFAULT_OPACITY: f32 = 0.95;

/// How much chrome the window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    /// Only the terminal: no sidebar, tabs, captions or status bar, and the window buttons
    /// hidden until the pointer reaches the top-left corner.
    TerminalOnly,
    /// Tabs on top, no sidebar and no status bar.
    Minimal,
    /// The sidebar and the status bar.
    #[default]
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
            Item::Ssh => ("SSH host", "only in remote panes"),
            Item::Folder => ("Folder", "the focused pane's folder"),
            Item::Branch => ("Branch", "and its worktree"),
            Item::Changes => ("Changes", "hidden when clean"),
            Item::PullRequest => ("Pull request", "needs gh"),
            Item::Command => ("Command", "after 3s, and exit codes"),
            Item::Agent => ("Agent waiting", "from any tab"),
            Item::Docker => ("Docker", "running containers"),
            Item::Network => ("Network rate", "down and up"),
            Item::LocalIp => ("Local IP", "while a network is up"),
            Item::TailscaleIp => ("Tailscale IP", "while connected"),
            Item::Cpu => ("CPU", "use across all cores"),
            Item::Memory => ("Memory", "used over installed"),
            Item::Disk => ("Disk", "free on the startup disk"),
            Item::Battery => ("Battery", "hidden on mains at 100%"),
            Item::Clock => ("Clock", "the date in Full"),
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
    pub font: Font,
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
    /// The `keybind` lines, in order.
    pub keybinds: Vec<Keybind>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            layout: Layout::Balanced,
            theme: Theme::Graphite,
            font: Font::JetBrainsMono,
            font_size: theme::DEFAULT_SIZE,
            ligatures: true,
            status_bar: true,
            status_items: Items::default(),
            context_panel: false,
            group_tabs: true,
            pane_captions: true,
            hide_window_buttons: true,
            translucent_chrome: false,
            opacity: DEFAULT_OPACITY,
            show_ip: true,
            system_layout: SystemLayout::Strip,
            ssh_tint: Tint::Theme,
            scrollback: DEFAULT_SCROLLBACK,
            shell_integration: true,
            persist_sessions: false,
            issue_url: None,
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
            match (key.trim(), value.trim()) {
                ("ssh-tint", "off" | "none" | "false") => s.ssh_tint = Tint::Off,
                ("ssh-tint", "theme") => s.ssh_tint = Tint::Theme,
                ("ssh-tint", value) => match hex(value) {
                    Some(c) => s.ssh_tint = Tint::Color(c),
                    None => bad("a #rrggbb color, `theme` or `off`"),
                },
                ("ligatures", v) => on_off(v, &mut s.ligatures, &mut bad),
                ("status-bar", v) => on_off(v, &mut s.status_bar, &mut bad),
                ("group-tabs", v) => on_off(v, &mut s.group_tabs, &mut bad),
                ("pane-captions", v) => on_off(v, &mut s.pane_captions, &mut bad),
                ("hide-window-buttons", v) => on_off(v, &mut s.hide_window_buttons, &mut bad),
                ("translucent-chrome", v) => on_off(v, &mut s.translucent_chrome, &mut bad),
                ("show-ip", v) => on_off(v, &mut s.show_ip, &mut bad),
                ("shell-integration", v) => on_off(v, &mut s.shell_integration, &mut bad),
                ("persist-sessions", v) => on_off(v, &mut s.persist_sessions, &mut bad),
                ("issue-url", "") => s.issue_url = None,
                ("issue-url", v) => {
                    if v.contains(crate::links::ID) && (v.starts_with("https://") || v.starts_with("http://")) {
                        s.issue_url = Some(v.to_string());
                    } else {
                        bad("an http(s) URL with `{id}` in it, or nothing");
                    }
                }
                ("keybind", v) => match keymap::parse_line(v) {
                    Ok(bind) => s.keybinds.push(bind),
                    Err(e) => warn(n + 1, &e),
                },
                ("context-panel", v) => match flag(v) {
                    Some(on) => context_panel = Some(on),
                    None => bad("`on` or `off`"),
                },
                ("scrollback", value) => match value.replace('_', "").parse::<usize>() {
                    Ok(rows) if rows <= MAX_SCROLLBACK => s.scrollback = rows,
                    _ => bad("a number of rows from 0 to 1000000"),
                },
                ("system-layout", "strip") => s.system_layout = SystemLayout::Strip,
                ("system-layout", "rail") => s.system_layout = SystemLayout::Rail,
                ("system-layout", _) => bad("`strip` or `rail`"),
                ("layout", v) => match Layout::from_key(v) {
                    Some(l) => s.layout = l,
                    None => bad("`terminal-only`, `minimal`, `balanced` or `full`"),
                },
                ("theme", v) => match Theme::from_key(v) {
                    Some(t) => s.theme = t,
                    None => bad("`graphite`, `graphite-light`, `rose-pine` or `ayu`"),
                },
                ("font", v) => match Font::from_key(v) {
                    Some(f) => s.font = f,
                    None => bad("`jetbrains-mono`, `menlo` or `sf-mono`"),
                },
                ("font-size", v) => match v.parse::<f32>() {
                    Ok(pt) if (theme::MIN_SIZE..=theme::MAX_SIZE).contains(&pt) => s.font_size = pt,
                    _ => bad("a size in points from 9 to 24"),
                },
                ("opacity", v) => match v.parse::<f32>() {
                    Ok(o) if (0.5..=1.0).contains(&o) => s.opacity = o,
                    _ => bad("a number from 0.5 to 1"),
                },
                (key, v) if key.starts_with("status-") && Item::ALL.iter().any(|i| i.key() == key) => {
                    let item = Item::ALL.into_iter().find(|i| i.key() == key).expect("known");
                    match flag(v) {
                        Some(on) => s.status_items.set(item, on),
                        None => bad("`on` or `off`"),
                    }
                }
                (key, _) => warn(n + 1, &format!("unknown setting `{key}`")),
            }
        }
        s.context_panel = context_panel.unwrap_or(s.layout == Layout::Full);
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

    /// The background while the active tab is on SSH, if any.
    pub fn ssh_tint(&self) -> Option<Rgb> {
        match self.ssh_tint {
            Tint::Theme => Some(theme::p().ssh_tint),
            Tint::Off => None,
            Tint::Color(c) => Some(c),
        }
    }

    /// The config line value of `key`, as this version writes it.
    pub fn value(&self, key: &str) -> Option<String> {
        let on = |b: bool| if b { "on" } else { "off" }.to_string();
        Some(match key {
            "layout" => self.layout.key().into(),
            "theme" => self.theme.key().into(),
            "font" => self.font.key().into(),
            "font-size" => trim(self.font_size),
            "ligatures" => on(self.ligatures),
            "status-bar" => on(self.status_bar),
            "group-tabs" => on(self.group_tabs),
            "pane-captions" => on(self.pane_captions),
            "hide-window-buttons" => on(self.hide_window_buttons),
            "translucent-chrome" => on(self.translucent_chrome),
            "show-ip" => on(self.show_ip),
            "context-panel" => on(self.context_panel),
            "shell-integration" => on(self.shell_integration),
            "persist-sessions" => on(self.persist_sessions),
            "opacity" => trim(self.opacity),
            "system-layout" => self.system_layout.key().into(),
            key => on(self.status_items.shows(Item::ALL.into_iter().find(|i| i.key() == key)?)),
        })
    }
}

/// A number without trailing zeros: `13`, `0.95`.
fn trim(v: f32) -> String {
    let s = format!("{:.2}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// `text` with each of `pairs` set: the key's last line rewritten in place, or a line appended
/// when the key is absent. Every other line is kept as it was.
pub fn rewrite(text: &str, pairs: &[(&str, String)]) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    for (key, value) in pairs {
        let line = format!("{key} = {value}");
        let at = lines.iter().rposition(|l| {
            let l = l.trim();
            !l.starts_with('#') && l.split_once('=').is_some_and(|(k, _)| k.trim() == *key)
        });
        match at {
            Some(i) => lines[i] = line,
            None => lines.push(line),
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Writes `keys` of `settings` to the config file at `path`, keeping everything else in it.
pub fn save(path: &Path, settings: &Settings, keys: &[&str]) -> std::io::Result<()> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let pairs: Vec<(&str, String)> = keys.iter().filter_map(|k| settings.value(k).map(|v| (*k, v))).collect();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, rewrite(&text, &pairs))
}

/// The config folder's name.
const DIR: &str = "lena";

/// The config folder's name before the app was renamed to Lena.
const LEGACY_DIR: &str = "terminal";

/// Where the config file is: `<config home>/lena/config`. The first time it runs without that
/// folder and with the folder from before the rename, it copies the old folder's files over
/// (the old folder stays, untouched); when the copy fails it keeps using the old folder.
pub fn path() -> Option<PathBuf> {
    static PATH: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(migrate(&base).join("config"))
    })
    .clone()
}

/// The config folder under `base`, after copying the one from before the rename to it if
/// there is no new one yet; the old folder when the copy fails.
fn migrate(base: &Path) -> PathBuf {
    let (dir, legacy) = (base.join(DIR), base.join(LEGACY_DIR));
    if dir.exists() || !legacy.is_dir() {
        return dir;
    }
    match copy_dir(&legacy, &dir) {
        Ok(()) => {
            eprintln!(
                "lena: copied the settings from {} to {}",
                legacy.display(),
                dir.display()
            );
            dir
        }
        Err(e) => {
            eprintln!(
                "lena: cannot copy {} to {}: {e}; reading the old folder",
                legacy.display(),
                dir.display()
            );
            let _ = std::fs::remove_dir_all(&dir);
            legacy
        }
    }
}

/// Copies the files and folders in `from` to a new folder `to`.
fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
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
mod tests {
    use super::*;

    fn parse(text: &str) -> (Settings, Vec<usize>) {
        let mut warned = Vec::new();
        let settings = Settings::parse(text, |line, _| warned.push(line));
        (settings, warned)
    }

    #[test]
    fn the_ssh_tint_takes_a_color_theme_or_off() {
        assert_eq!(parse("ssh-tint = #102030").0.ssh_tint, Tint::Color([0x10, 0x20, 0x30]));
        assert_eq!(parse("# plain\nssh-tint = off").0.ssh_tint, Tint::Off);
        assert_eq!(parse("ssh-tint = theme").0.ssh_tint, Tint::Theme);
        assert_eq!(parse("").0, Settings::default());
    }

    #[test]
    fn sessions_persist_only_when_asked() {
        assert!(!parse("").0.persist_sessions);
        assert!(parse("persist-sessions = on").0.persist_sessions);
        assert_eq!(
            parse("persist-sessions = on").0.value("persist-sessions").as_deref(),
            Some("on")
        );
    }

    #[test]
    fn ligatures_turn_off() {
        assert!(parse("").0.ligatures);
        assert!(!parse("ligatures = off").0.ligatures);
        let (settings, warned) = parse("ligatures = maybe");
        assert!(settings.ligatures);
        assert_eq!(warned, vec![1]);
    }

    #[test]
    fn the_scrollback_takes_a_row_count() {
        assert_eq!(parse("").0.scrollback, DEFAULT_SCROLLBACK);
        assert_eq!(parse("scrollback = 50_000").0.scrollback, 50_000);
        assert_eq!(parse("scrollback = 0").0.scrollback, 0);
        let (settings, warned) = parse("scrollback = lots\nscrollback = 2000000");
        assert_eq!((settings.scrollback, warned), (DEFAULT_SCROLLBACK, vec![1, 2]));
    }

    #[test]
    fn appearance_keys_parse_and_check_their_range() {
        let (s, warned) = parse(
            "layout = full\ntheme = rose-pine\nfont = menlo\nfont-size = 15\nopacity = 0.8\nshow-ip = off\nstatus-bar = off\ngroup-tabs = no",
        );
        assert!(warned.is_empty());
        assert_eq!(
            (s.layout, s.theme, s.font),
            (Layout::Full, Theme::RosePine, Font::Menlo)
        );
        assert_eq!((s.font_size, s.opacity), (15.0, 0.8));
        assert!(!s.show_ip && !s.status_bar && !s.group_tabs);
        let (s, warned) = parse("opacity = 0.2\nfont-size = 80\ntheme = neon\nlayout = huge");
        assert_eq!(warned, vec![1, 2, 3, 4]);
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn bad_lines_are_skipped_with_a_warning() {
        let (settings, warned) = parse("# comment\nssh-tint = red\nfoo = x\nnonsense\n");
        assert_eq!(settings, Settings::default());
        assert_eq!(warned, vec![2, 3, 4]);
    }

    #[test]
    fn rewriting_keeps_comments_order_and_unknown_keys() {
        let text = "# mine\nfoo = bar\ntheme = ayu\n\nscrollback = 500\n";
        let out = rewrite(text, &[("theme", "rose-pine".into()), ("opacity", "0.9".into())]);
        assert_eq!(
            out,
            "# mine\nfoo = bar\ntheme = rose-pine\n\nscrollback = 500\nopacity = 0.9\n"
        );
        assert_eq!(rewrite("", &[("font-size", "14".into())]), "font-size = 14\n");
    }

    #[test]
    fn values_round_trip_through_the_parser() {
        let s = Settings {
            layout: Layout::Minimal,
            theme: Theme::GraphiteLight,
            font: Font::SfMono,
            font_size: 15.0,
            ligatures: false,
            status_bar: false,
            group_tabs: false,
            pane_captions: false,
            hide_window_buttons: false,
            translucent_chrome: true,
            opacity: 0.85,
            show_ip: false,
            shell_integration: false,
            ..Settings::default()
        };
        let keys = [
            "shell-integration",
            "layout",
            "theme",
            "font",
            "font-size",
            "ligatures",
            "status-bar",
            "group-tabs",
            "pane-captions",
            "hide-window-buttons",
            "translucent-chrome",
            "opacity",
            "show-ip",
        ];
        let pairs: Vec<(&str, String)> = keys.iter().map(|k| (*k, s.value(k).unwrap())).collect();
        assert_eq!(parse(&rewrite("", &pairs)), (s, vec![]));
    }

    #[test]
    fn the_context_panel_follows_the_layout_unless_set() {
        assert!(!parse("").0.context_panel);
        assert!(parse("layout = full").0.context_panel);
        assert!(!parse("layout = full\ncontext-panel = off").0.context_panel);
        assert!(parse("context-panel = on\nlayout = balanced").0.context_panel);
        let (s, warned) = parse("context-panel = maybe");
        assert_eq!((s.context_panel, warned), (false, vec![1]));
        let on = Settings {
            context_panel: true,
            ..Settings::default()
        };
        assert_eq!(on.value("context-panel").as_deref(), Some("on"));
    }

    #[test]
    fn shell_integration_turns_off() {
        assert!(parse("").0.shell_integration);
        assert!(!parse("shell-integration = off").0.shell_integration);
        let (s, warned) = parse("shell-integration = later");
        assert_eq!((s.shell_integration, warned), (true, vec![1]));
    }

    #[test]
    fn status_bar_parts_turn_off_one_by_one() {
        let (s, warned) = parse("status-local-ip = off\nstatus-git = off\nstatus-cpu = maybe");
        assert_eq!(warned, vec![3]);
        assert!(!s.status_items.shows(Item::LocalIp) && !s.status_items.shows(Item::Branch));
        assert!(s.status_items.shows(Item::TailscaleIp) && s.status_items.shows(Item::Cpu));
        assert_eq!(s.value("status-git").as_deref(), Some("off"));
        assert_eq!(s.value("status-clock").as_deref(), Some("on"));
    }

    #[test]
    fn the_issue_url_needs_a_placeholder() {
        assert_eq!(parse("").0.issue_url, None);
        assert_eq!(parse("issue-url =").0, (Settings::default()));
        let url = "https://linear.app/acme/issue/{id}";
        assert_eq!(parse(&format!("issue-url = {url}")).0.issue_url.as_deref(), Some(url));
        let (s, warned) = parse("issue-url = https://linear.app/acme/issue/\nissue-url = javascript:{id}");
        assert_eq!((s.issue_url, warned), (None, vec![1, 2]));
    }

    #[test]
    fn keybind_lines_collect_in_order() {
        let (s, warned) =
            parse("keybind = cmd+e = split_right\nkeybind = cmd+k = none\nkeybind = cmd+e = brew\nkeybind = nope");
        assert_eq!(warned, vec![3, 4]);
        assert_eq!(s.keybinds.len(), 2);
        assert_eq!(s.keybinds[1].action, None);
    }

    #[test]
    fn the_old_config_folder_is_copied_once() {
        let base = std::env::temp_dir().join(format!("lena-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("terminal/sub")).unwrap();
        std::fs::write(base.join("terminal/config"), "theme = ayu\n").unwrap();
        std::fs::write(base.join("terminal/sub/x"), "y").unwrap();
        assert_eq!(migrate(&base), base.join("lena"));
        assert_eq!(
            std::fs::read_to_string(base.join("lena/config")).unwrap(),
            "theme = ayu\n"
        );
        assert_eq!(std::fs::read_to_string(base.join("lena/sub/x")).unwrap(), "y");
        assert!(base.join("terminal/config").exists(), "the old folder stays");
        std::fs::write(base.join("terminal/config"), "theme = graphite\n").unwrap();
        migrate(&base);
        assert_eq!(
            std::fs::read_to_string(base.join("lena/config")).unwrap(),
            "theme = ayu\n",
            "only once"
        );
        let fresh = base.join("fresh");
        assert_eq!(migrate(&fresh), fresh.join("lena"));
        assert!(!fresh.join("lena").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_network_rate_and_disk_start_off_and_turn_on() {
        let d = Items::default();
        assert!(!d.shows(Item::Network) && !d.shows(Item::Disk));
        assert!(d.shows(Item::LocalIp) && d.shows(Item::Command) && d.shows(Item::Agent));
        let (s, warned) = parse("status-network = on\nstatus-disk = on\nstatus-ssh = off");
        assert!(warned.is_empty());
        assert!(s.status_items.shows(Item::Network) && s.status_items.shows(Item::Disk));
        assert!(!s.status_items.shows(Item::Ssh));
        assert_eq!(s.value("status-disk").as_deref(), Some("on"));
    }

    #[test]
    fn every_part_has_a_distinct_key_and_the_minimal_set_never_leaves() {
        let mut keys: Vec<&str> = Item::ALL.iter().map(|i| i.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Item::ALL.len());
        let mut ranks: Vec<u8> = Item::ALL.iter().filter_map(|i| i.rank()).collect();
        ranks.sort_unstable();
        assert_eq!(ranks, (1..=11).collect::<Vec<u8>>());
        for i in Item::MINIMAL {
            assert!(i.rank().is_none() || i == Item::Folder, "{i:?}");
        }
        let m = Items::minimal();
        assert_eq!(Item::ALL.iter().filter(|i| m.shows(**i)).count(), 5);
    }

    #[test]
    fn the_system_layout_is_remembered() {
        assert_eq!(parse("").0.system_layout, SystemLayout::Strip);
        let s = parse("system-layout = rail").0;
        assert_eq!(s.system_layout, SystemLayout::Rail);
        assert_eq!(s.value("system-layout").as_deref(), Some("rail"));
        assert_eq!(parse("system-layout = side").1, vec![1]);
    }

    #[test]
    fn numbers_drop_trailing_zeros() {
        assert_eq!(
            (trim(13.0), trim(0.95), trim(0.5)),
            ("13".into(), "0.95".into(), "0.5".into())
        );
    }
}
