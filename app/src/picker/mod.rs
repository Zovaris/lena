//! The pickers: a fuzzy list over the top of the window. ⌘P lists the project folders in
//! `$CODES` and opens the chosen one in a new tab; ⌘⇧P, the command palette, lists every action
//! with its shortcut and runs the chosen one; ⌘⇧H lists the hosts and opens an `ssh` tab to the
//! chosen one (⌘Return: a split) from the Connect sheet, which also searches by address, user
//! and source, filters by source with chips (Tab and ⇧Tab move between them) and previews what
//! Lena knows of the selected host; ⌘⇧K lists the saved passwords and pastes the chosen one.
//! Typing filters, Up and Down move, Return picks and Escape closes.

use std::path::{Path, PathBuf};

use rune::{Key, KeyEvent};

use crate::actions::{ACTIONS, Action};
use crate::chrome::icons;
use crate::fuzzy;
use crate::intent::Intents;
use crate::paths::{home, tilde};
use crate::theme::{color, p};

/// Width of the list.
const W: f32 = 560.0;
/// Height of a row.
const ROW_H: f32 = 30.0;
/// The most rows shown at once; the list scrolls to keep the selected one in view.
const ROWS: usize = 10;
/// The interface font, as the chrome uses it.
const UI_FAMILY: &str = "System Font, .SF NS, Helvetica Neue";

/// What a picker lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Projects,
    Palette,
    Hosts,
    Passwords,
    /// The detached shells in the session server.
    Sessions,
    /// The groups to move the active tab to.
    Groups,
    /// The agents to send a command block to.
    Agents,
}

/// What picking an item does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    /// Open a new tab in this folder.
    Open(PathBuf),
    Run(Action),
    /// Run this `ssh` command in a new tab, or in a split beside the focused pane.
    Connect {
        argv: Vec<String>,
        split: bool,
    },
    /// Paste the password with this label.
    Password(String),
    /// Open the server session in a new tab.
    Attach(u64),
    /// End the server session.
    Kill(u64),
    /// Move the active tab to this group, or to a new one with `None`.
    Group(Option<crate::groups::GroupId>),
    /// Paste this text into the agent in this tab's pane.
    SendTo {
        tab: usize,
        pane: crate::panes::PaneId,
        text: String,
    },
}

/// One line of a picker: what it is called, what it shows on the right, and what picking it
/// does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub title: String,
    pub detail: String,
    pub pick: Pick,
    /// Where a host comes from, which picks its icon.
    pub source: Option<crate::hosts::Kind>,
    /// Whether the host is online, for Tailscale peers.
    pub online: Option<bool>,
    /// What the Connect sheet knows of a host.
    pub card: Option<Box<Card>>,
}

/// A host as the Connect sheet shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    /// What the search matches: name, address, user and source.
    pub search: String,
    pub pinned: bool,
    /// The preview's facts, each a label and its value.
    pub facts: Vec<(&'static str, String)>,
}

/// The Connect sheet's source filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Chip {
    #[default]
    All,
    Config,
    Tailscale,
    Pinned,
}

impl Chip {
    pub const ALL: [Chip; 4] = [Chip::All, Chip::Config, Chip::Tailscale, Chip::Pinned];

    pub fn label(self) -> &'static str {
        match self {
            Chip::All => crate::t!("connect.chip.all"),
            Chip::Config => crate::t!("connect.chip.config"),
            Chip::Tailscale => crate::t!("connect.chip.tailscale"),
            Chip::Pinned => crate::t!("connect.chip.pinned"),
        }
    }

    /// Whether `item` is under this chip.
    pub fn holds(self, item: &Item) -> bool {
        use crate::hosts::Kind;
        match self {
            Chip::All => true,
            Chip::Config => item.source == Some(Kind::Config),
            Chip::Tailscale => item.source == Some(Kind::Tailscale),
            Chip::Pinned => item.card.as_ref().is_some_and(|c| c.pinned),
        }
    }
}

/// An open picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picker {
    pub kind: Kind,
    pub query: String,
    /// The selected line among [`Self::matches`].
    pub selected: usize,
    /// The Connect sheet's source filter.
    pub chip: Chip,
    items: Vec<Item>,
}

/// What a key did to a picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Response {
    Keep,
    Close,
    Pick(Pick),
}

impl Picker {
    pub fn new(kind: Kind, items: Vec<Item>) -> Self {
        Picker {
            kind,
            query: String::new(),
            selected: 0,
            chip: Chip::All,
            items,
        }
    }

    /// The project folders in `$CODES`.
    pub fn projects() -> Self {
        let items = project_dirs(&codes_dir())
            .into_iter()
            .map(|dir| Item {
                title: dir
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
                detail: tilde(&dir),
                pick: Pick::Open(dir),
                source: None,
                online: None,
                card: None,
            })
            .collect();
        Picker::new(Kind::Projects, items)
    }

    /// Every action but the palette itself, with its shortcut.
    pub fn palette() -> Self {
        let items = ACTIONS
            .iter()
            .filter(|e| e.action != Action::Palette)
            .map(|e| Item {
                title: e.name().into(),
                detail: crate::keymap::chord(e).map(|c| c.label()).unwrap_or_default(),
                pick: Pick::Run(e.action),
                source: None,
                online: None,
                card: None,
            })
            .collect();
        Picker::new(Kind::Palette, items)
    }

    /// Every host that answers SSH, pinned ones first, each with where it comes from, whether a
    /// Tailscale peer is online and what the preview says: `tabs` counts the tabs open to each
    /// host by name, and `now` (seconds since 1970) dates the last connection.
    pub fn hosts(hosts: &crate::hosts::Hosts, tabs: &std::collections::HashMap<String, usize>, now: u64) -> Self {
        let mut list = hosts.connectable();
        list.sort_by_key(|h| !h.pinned);
        let items = list
            .into_iter()
            .map(|h| {
                let card = Card {
                    search: format!(
                        "{} {} {} {}",
                        h.name,
                        h.hostname.as_deref().unwrap_or_default(),
                        h.user.as_deref().unwrap_or_default(),
                        h.kind.label()
                    ),
                    pinned: h.pinned,
                    facts: facts(hosts, &h, tabs, now),
                };
                Item {
                    detail: h.address(),
                    pick: Pick::Connect {
                        argv: h.argv(),
                        split: false,
                    },
                    source: Some(h.kind),
                    online: h.online,
                    card: Some(Box::new(card)),
                    title: h.name,
                }
            })
            .collect();
        Picker::new(Kind::Hosts, items)
    }

    /// How many hosts each chip holds.
    pub fn count(&self, chip: Chip) -> usize {
        self.items.iter().filter(|i| chip.holds(i)).count()
    }

    /// The saved passwords' labels, those for `host` (the focused pane's) first.
    pub fn passwords(vault: &crate::passwords::Vault, host: Option<&str>) -> Self {
        let items = vault
            .ordered(host)
            .into_iter()
            .map(|e| Item {
                title: e.label.clone(),
                detail: e.host.clone().unwrap_or_default(),
                pick: Pick::Password(e.label.clone()),
                source: None,
                online: None,
                card: None,
            })
            .collect();
        Picker::new(Kind::Passwords, items)
    }

    /// The server's detached sessions, newest first: the title and the folder each started in.
    /// Return opens one in a new tab, ⌘⌫ ends it.
    pub fn sessions(list: Vec<crate::mux::proto::Info>) -> Self {
        let mut list: Vec<_> = list.into_iter().filter(|s| !s.attached).collect();
        list.sort_by_key(|s| std::cmp::Reverse(s.id));
        let items = list
            .into_iter()
            .map(|s| Item {
                title: s.title,
                detail: s.cwd.map(|c| tilde(Path::new(&c))).unwrap_or_default(),
                pick: Pick::Attach(s.id),
                source: None,
                online: None,
                card: None,
            })
            .collect();
        Picker::new(Kind::Sessions, items)
    }

    /// The groups to move the active tab to, all but `current`, then a new one.
    pub fn groups(groups: &crate::groups::Groups, current: crate::groups::GroupId) -> Self {
        use crate::groups::Origin;
        let item = |title: String, detail: String, pick| Item {
            title,
            detail,
            pick,
            source: None,
            online: None,
            card: None,
        };
        let detail = |g: &crate::groups::Group| match &g.origin {
            Some(Origin::Repo(d) | Origin::Folder(d)) => tilde(d),
            Some(Origin::Host(h)) => h.clone(),
            Some(Origin::Home) => "~".into(),
            None => String::new(),
        };
        let items = groups
            .list()
            .iter()
            .filter(|g| g.id != current)
            .map(|g| item(g.shown_name().to_string(), detail(g), Pick::Group(Some(g.id))))
            .chain([item(
                crate::t!("picker.new-group").into(),
                String::new(),
                Pick::Group(None),
            )])
            .collect();
        Picker::new(Kind::Groups, items)
    }

    /// The items that match the query, best first.
    pub fn matches(&self) -> Vec<&Item> {
        let found = fuzzy::filter(&self.query, &self.items, |i| match &i.card {
            Some(c) => c.search.as_str(),
            None => i.title.as_str(),
        });
        found.into_iter().filter(|i| self.chip.holds(i)).collect()
    }

    /// Adds `text` to the query and selects the best match.
    pub fn type_text(&mut self, text: &str) {
        self.query.extend(text.chars().filter(|c| !c.is_control()));
        self.selected = 0;
    }

    pub fn on_key(&mut self, ev: &KeyEvent) -> Response {
        let count = self.matches().len();
        match &ev.key {
            Key::Escape => return Response::Close,
            Key::Enter => {
                return match self.matches().get(self.selected) {
                    Some(item) => Response::Pick(match item.pick.clone() {
                        Pick::Connect { argv, .. } => Pick::Connect {
                            argv,
                            split: ev.mods.cmd,
                        },
                        pick => pick,
                    }),
                    None => Response::Keep,
                };
            }
            Key::Tab if self.kind == Kind::Hosts => {
                let at = Chip::ALL.iter().position(|c| *c == self.chip).unwrap_or(0);
                let n = Chip::ALL.len();
                self.chip = Chip::ALL[if ev.mods.shift { (at + n - 1) % n } else { (at + 1) % n }];
                self.selected = 0;
            }
            Key::Up => self.selected = self.selected.checked_sub(1).unwrap_or(count.saturating_sub(1)),
            Key::Down | Key::Tab => {
                self.selected = if self.selected + 1 >= count {
                    0
                } else {
                    self.selected + 1
                }
            }
            Key::Backspace if ev.mods.cmd && self.kind == Kind::Sessions => {
                if let Some(Pick::Attach(id)) = self.matches().get(self.selected).map(|i| i.pick.clone()) {
                    self.items.retain(|i| i.pick != Pick::Attach(id));
                    self.selected = self.selected.min(self.matches().len().saturating_sub(1));
                    return Response::Pick(Pick::Kill(id));
                }
            }
            Key::Backspace if ev.mods.cmd || ev.mods.alt => {
                self.query.clear();
                self.selected = 0;
            }
            Key::Backspace => {
                self.query.pop();
                self.selected = 0;
            }
            Key::Text(t) if !ev.mods.ctrl && !ev.mods.cmd => self.type_text(t),
            _ => {}
        }
        Response::Keep
    }
}

/// The preview's facts for `h`: where it comes from, the config file and line that name it, its
/// port, its status when known, when it was last connected to and the tabs open to it.
fn facts(
    hosts: &crate::hosts::Hosts,
    h: &crate::hosts::Host,
    tabs: &std::collections::HashMap<String, usize>,
    now: u64,
) -> Vec<(&'static str, String)> {
    let mut out = vec![(crate::t!("connect.fact.source"), h.kind.title().to_string())];
    if let Some((file, line)) = &h.origin {
        out.push((crate::t!("connect.fact.config"), format!("{}:{line}", tilde(file))));
    }
    out.push((crate::t!("connect.fact.port"), h.port.unwrap_or(22).to_string()));
    if let Some(status) = hosts.status(h) {
        out.push((crate::t!("connect.fact.status"), status.to_string()));
    }
    out.push((
        crate::t!("connect.fact.last"),
        h.last
            .map_or_else(|| crate::t!("connect.never").to_string(), |t| crate::hosts::ago(now, t)),
    ));
    let open = tabs.get(&h.name).copied().unwrap_or(0);
    out.push((crate::t!("connect.fact.tabs"), open.to_string()));
    out
}

/// The projects folder: `CODES` as `~/.zshenv.local` exports it (the app started from the Dock
/// does not see shell variables), else the `CODES` the app was started with, else `~/Codes`.
pub fn codes_dir() -> PathBuf {
    let home = home().unwrap_or_else(|| PathBuf::from("/"));
    std::fs::read_to_string(home.join(".zshenv.local"))
        .ok()
        .and_then(|zshenv| codes_from(&zshenv, &home))
        .or_else(|| std::env::var_os("CODES").map(PathBuf::from))
        .unwrap_or_else(|| home.join("Codes"))
}

/// The folder an `export CODES=...` line in `zshenv` names, with `~` and `$HOME` expanded.
pub fn codes_from(zshenv: &str, home: &Path) -> Option<PathBuf> {
    let value = zshenv
        .lines()
        .rev()
        .find_map(|line| line.trim().strip_prefix("export CODES="))?;
    let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
    if value.is_empty() {
        return None;
    }
    let home = home.to_string_lossy();
    let value = match value.strip_prefix('~') {
        Some(rest) => format!("{home}{rest}"),
        None => value.replace("${HOME}", &home).replace("$HOME", &home),
    };
    Some(PathBuf::from(value))
}

/// The folders in `dir` that are not hidden, by name.
pub fn project_dirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    out.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    out
}

mod connect;
mod view;

pub use view::view;

#[cfg(test)]
mod tests;
