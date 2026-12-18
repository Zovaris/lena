//! The pickers: a fuzzy list over the top of the window. ⌘P lists the project folders in
//! `$CODES` and opens the chosen one in a new tab; ⌘⇧P, the command palette, lists every action
//! with its shortcut and runs the chosen one; ⌘⇧H lists the hosts and opens an `ssh` tab to the
//! chosen one (⌘Return: a split), and ⌘⇧K lists the saved passwords and pastes the chosen one.
//! Typing filters, Up and Down move, Return picks and Escape closes.

use std::path::{Path, PathBuf};

use rune::{Align, El, Family, Icon, Key, KeyEvent, Side, TextStyle, col, el, icon, row, text};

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
}

/// An open picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picker {
    pub kind: Kind,
    pub query: String,
    /// The selected line among [`Self::matches`].
    pub selected: usize,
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
                title: e.title.into(),
                detail: crate::keymap::chord(e).map(|c| c.label()).unwrap_or_default(),
                pick: Pick::Run(e.action),
                source: None,
                online: None,
            })
            .collect();
        Picker::new(Kind::Palette, items)
    }

    /// Every host, with an icon for where it comes from and whether a Tailscale peer is online.
    pub fn hosts(hosts: &crate::hosts::Hosts) -> Self {
        let items = hosts
            .all()
            .into_iter()
            .map(|h| Item {
                detail: h.detail(),
                pick: Pick::Connect {
                    argv: h.argv(),
                    split: false,
                },
                source: Some(h.kind),
                online: h.online,
                title: h.name,
            })
            .collect();
        Picker::new(Kind::Hosts, items)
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
            .map(|g| item(g.name.clone(), detail(g), Pick::Group(Some(g.id))))
            .chain([item("New group".into(), String::new(), Pick::Group(None))])
            .collect();
        Picker::new(Kind::Groups, items)
    }

    /// The items that match the query, best first.
    pub fn matches(&self) -> Vec<&Item> {
        fuzzy::filter(&self.query, &self.items, |i| i.title.as_str())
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

fn ui(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).family(Family::Named(UI_FAMILY))
}

/// The picker over a window `size` points big, centred over the terminal right of `left`, with a clear layer under the top row behind it
/// that closes it when pressed (the window buttons stay clear).
pub fn view<S: Intents>(picker: &Picker, size: (f32, f32), left: f32) -> [El; 2] {
    let scrim = el()
        .key("picker-scrim")
        .anchored_rect([0.0, crate::chrome::TOP, 0.0, 0.0], Side::Right, Align::Start, 0.0)
        .size(size.0, (size.1 - crate::chrome::TOP).max(0.0))
        .on_press(|s: &mut S| *s.picker() = None);
    let (placeholder, glyph): (&str, &'static Icon) = match picker.kind {
        Kind::Projects => ("Open a project", &icons::FOLDER),
        Kind::Palette => ("Run a command", &icons::SEARCH),
        Kind::Hosts => ("Connect to a host", &icons::SERVER),
        Kind::Passwords => ("Paste a password", &icons::KEY_ROUND),
        Kind::Groups => ("Move the tab to a group", &icons::FOLDER),
        Kind::Sessions => ("Open a detached session  ·  ⌘⌫ ends it", &icons::SQUARE_TERMINAL),
    };
    let query = if picker.query.is_empty() {
        text(placeholder).font(ui(14.0, 400.0)).color(color(p().faint))
    } else {
        text(picker.query.as_str()).font(ui(14.0, 400.0)).color(color(p().fg))
    };
    let field = row()
        .key("picker-query")
        .h(40.0)
        .px(14.0)
        .gap(10.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .child(
            icon(&icons::SEARCH, 15.0)
                .color(color(p().faint))
                .icon_stroke_scale(0.875),
        )
        .child(
            row()
                .center_y()
                .child(query)
                .child(el().size(1.0, 16.0).fill(color(p().fg))),
        );
    let matches = picker.matches();
    let first = picker.selected.saturating_sub(ROWS - 1);
    let mut list = col().key("picker-list").padding(4.0);
    for (i, item) in matches.iter().enumerate().skip(first).take(ROWS) {
        list = list.child(line::<S>(i, item, i == picker.selected, picker.kind, glyph));
    }
    if matches.is_empty() {
        list = list.child(
            row().h(ROW_H).px(10.0).center_y().child(
                text(match picker.kind {
                    _ if !picker.items.is_empty() => "No matches".into(),
                    Kind::Projects => format!("No folders in {}", tilde(&codes_dir())),
                    Kind::Hosts => "No hosts yet: add one in Settings, Hosts".into(),
                    Kind::Passwords => "No passwords yet: add one in Settings, Passwords".into(),
                    Kind::Sessions => "No detached sessions".into(),
                    Kind::Groups => "No matches".into(),
                    Kind::Palette => "No matches".into(),
                })
                .font(ui(13.0, 400.0))
                .color(color(p().faint)),
            ),
        );
    }
    let room = size.0 - left;
    let x = left + ((room - W) / 2.0).max(8.0);
    let panel = col()
        .key("picker")
        .anchored_rect([x, crate::chrome::TOP + 48.0, 0.0, 0.0], Side::Right, Align::Start, 0.0)
        .w(W.min(room - 16.0))
        .radius(10.0)
        .fill(color(p().bar))
        .border(1.0, color(p().line))
        .shadow(8.0, 32.0, color([0, 0, 0]).alpha(0.45))
        .clip_rounded(10.0)
        .child(field)
        .child(list)
        .children(footer(picker.kind));
    [scrim, panel]
}

/// What Return does, under the hosts and passwords.
fn footer(kind: Kind) -> Option<El> {
    let hint = match kind {
        Kind::Hosts => "↩ opens a tab   ⌘↩ opens a split",
        Kind::Passwords => "↩ pastes it into the focused pane; it is never shown",
        Kind::Projects | Kind::Palette | Kind::Sessions | Kind::Groups => return None,
    };
    Some(
        row()
            .key("picker-footer")
            .h(28.0)
            .px(14.0)
            .center_y()
            .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
            .child(text(hint).font(ui(11.5, 400.0)).color(color(p().faint))),
    )
}

/// Line `i` of the list: an icon but in the palette, the title (with a dot for an online or
/// offline peer), and the path, address or shortcut on the right. A press picks it.
fn line<S: Intents>(i: usize, item: &Item, selected: bool, kind: Kind, glyph: &'static Icon) -> El {
    let ink = if selected { p().fg } else { p().dim };
    let lead = (kind != Kind::Palette).then(|| {
        icon(item.source.map_or(glyph, icons::host), 14.0)
            .color(color(p().faint))
            .icon_stroke_scale(0.875)
    });
    let online = item.online.map(|on| {
        let dot = el().key(format!("picker-online-{i}")).size(6.0, 6.0).radius(3.0);
        if on {
            dot.fill(color(p().dim)).label("online")
        } else {
            dot.border(1.0, color(p().faint)).label("offline")
        }
    });
    let detail = match kind {
        Kind::Projects | Kind::Hosts | Kind::Passwords | Kind::Sessions | Kind::Groups => text(item.detail.as_str())
            .font(ui(12.0, 400.0))
            .color(color(p().faint))
            .truncate_head()
            .shrink(),
        Kind::Palette => text(item.detail.as_str()).font(ui(12.0, 400.0)).color(color(p().faint)),
    };
    let mut line = row()
        .key(format!("picker-item-{i}"))
        .h(ROW_H)
        .px(10.0)
        .gap(10.0)
        .center_y()
        .radius(6.0)
        .hover(color(p().hover))
        .children(lead)
        .child(
            text(item.title.as_str())
                .font(ui(13.0, 400.0))
                .color(color(ink))
                .max_lines(1),
        )
        .children(online)
        .child(el().grow(1.0))
        .child(detail)
        .on_press(move |s: &mut S, tx: &mut rune::Tx| {
            if let Some(picker) = s.picker() {
                picker.selected = i;
                let ev = KeyEvent {
                    key: Key::Enter,
                    mods: rune::Mods::default(),
                };
                let response = picker.on_key(&ev);
                s.respond(response, tx);
            }
        });
    if selected {
        line = line.fill(color(p().hover));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

    fn key(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            mods: Mods::default(),
        }
    }

    #[test]
    fn codes_comes_from_the_export_line() {
        let home = Path::new("/Users/me");
        assert_eq!(
            codes_from("export PATH=x\nexport CODES=\"$HOME/src\"\n", home),
            Some(PathBuf::from("/Users/me/src"))
        );
        assert_eq!(
            codes_from("export CODES=~/Work", home),
            Some(PathBuf::from("/Users/me/Work"))
        );
        assert_eq!(
            codes_from("export CODES='/opt/code'", home),
            Some(PathBuf::from("/opt/code"))
        );
        assert_eq!(codes_from("# nothing here", home), None);
    }

    #[test]
    fn project_folders_skip_files_and_hidden_ones() {
        let dir = std::env::temp_dir().join(format!("terminal-projects-{}", std::process::id()));
        for d in ["beta", "Alpha", ".hidden"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("notes.txt"), "").unwrap();
        let names: Vec<String> = project_dirs(&dir)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(names, ["Alpha", "beta"]);
    }

    #[test]
    fn typing_filters_and_return_picks_the_selected_match() {
        let mut p = Picker::palette();
        assert!(p.matches().iter().all(|i| i.pick != Pick::Run(Action::Palette)));
        p.type_text("splt dwn");
        assert_eq!(p.matches()[0].title, "Split down");
        assert_eq!(
            p.on_key(&key(Key::Enter)),
            Response::Pick(Pick::Run(Action::Split(crate::panes::Split::Down)))
        );
        p.on_key(&key(Key::Backspace));
        p.on_key(&key(Key::Up));
        assert_eq!(p.selected, p.matches().len() - 1, "Up from the first wraps to the last");
        p.on_key(&key(Key::Down));
        assert_eq!(p.selected, 0);
        p.type_text("zzzz");
        assert_eq!(p.on_key(&key(Key::Enter)), Response::Keep);
        assert_eq!(p.on_key(&key(Key::Escape)), Response::Close);
    }

    #[test]
    fn the_palette_shows_each_shortcut() {
        let p = Picker::palette();
        let find = p.matches().into_iter().find(|i| i.title == "Find").unwrap().clone();
        assert_eq!(find.detail, "⌘F");
    }

    #[test]
    fn the_palette_lists_actions_without_a_shortcut() {
        let mut p = Picker::palette();
        p.type_text("check for updates");
        let item = p.matches()[0].clone();
        assert_eq!(item.pick, Pick::Run(Action::CheckUpdates));
        assert_eq!(item.detail, "", "no keycap for an action without a shortcut");
    }
}
