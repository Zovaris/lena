//! Tab groups. Every tab belongs to one group: the repository its folder is in (the git work
//! tree's root), its SSH host, or Home for anything outside a repository. A tab opened with ⌘T
//! joins the tab it was opened from. When a shell reports a new folder at a prompt (not while a
//! command runs) in another project, its tab moves to that project's group; a group the user made
//! keeps its tabs. Repositories come first in the order they were made, then Home, then hosts.
//! The user can still move a tab, rename a group or make a new one. Groups collapse to their
//! header and close as a whole.
//!
//! [`Groups`] holds the groups; each tab holds its [`Member`]ship. [`SavedGroup`] is the plain
//! record the session layout writes.

use std::path::{Path, PathBuf};

use rune::TextEdit;

use crate::tab::{Tab, home};

/// A group's id, stable while the window is open. 0 is no group yet.
pub type GroupId = u32;

/// What a group was made for: new tabs that start there join it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Repo(PathBuf),
    /// A folder of its own: kept for layouts saved before Home.
    Folder(PathBuf),
    Host(String),
    /// Everything outside a repository.
    Home,
}

impl Origin {
    /// The project a tab starts in: its host on SSH, its work tree in git, else its folder.
    pub fn of(tab: &Tab) -> Origin {
        let place = &tab.place;
        if let Some(host) = &place.ssh {
            return Origin::Host(host.clone());
        }
        if let Some(git) = &place.git {
            return Origin::Repo(git.root.clone());
        }
        if place.cwd.is_some() {
            return Origin::Home;
        }
        Origin::at(tab.start_in.as_deref())
    }

    /// The project around `dir` (home when `None`): the nearest folder above it holding `.git`,
    /// short of the home folder, else Home.
    pub fn at(dir: Option<&Path>) -> Origin {
        let home = home();
        let Some(dir) = dir.map(Path::to_path_buf).or_else(|| home.clone()) else {
            return Origin::Home;
        };
        for up in dir.ancestors() {
            if Some(up) == home.as_deref() {
                break;
            }
            if up.join(".git").exists() {
                return Origin::Repo(up.to_path_buf());
            }
        }
        Origin::Home
    }

    /// Where its group is listed: repositories (and groups of their own) first, then Home,
    /// then hosts.
    fn rank(origin: Option<&Origin>) -> u8 {
        match origin {
            Some(Origin::Home) => 1,
            Some(Origin::Host(_)) => 2,
            _ => 0,
        }
    }

    /// What its group is called at first.
    pub fn name(&self) -> String {
        match self {
            Origin::Home => crate::t!("groups.home").into(),
            Origin::Host(host) => host.clone(),
            Origin::Repo(dir) | Origin::Folder(dir) if Some(dir.as_path()) == home().as_deref() => "~".into(),
            Origin::Repo(dir) | Origin::Folder(dir) => {
                dir.file_name().map_or("/".into(), |n| n.to_string_lossy().into_owned())
            }
        }
    }

    /// One word for the layout file: `repo:<dir>`, `dir:<dir>` or `host:<name>`.
    pub fn encode(&self) -> String {
        match self {
            Origin::Repo(d) => format!("repo:{}", d.display()),
            Origin::Folder(d) => format!("dir:{}", d.display()),
            Origin::Host(h) => format!("host:{h}"),
            Origin::Home => "home:".into(),
        }
    }

    pub fn decode(s: &str) -> Option<Origin> {
        let (kind, rest) = s.split_once(':')?;
        Some(match kind {
            "repo" => Origin::Repo(rest.into()),
            "dir" => Origin::Folder(rest.into()),
            "host" => Origin::Host(rest.into()),
            "home" => Origin::Home,
            _ => return None,
        })
    }
}

/// A tab's place in the groups.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Member {
    pub id: GroupId,
    /// Whether the sidebar lists the tab's panes under it; `None` lists them while it is active.
    pub expanded: Option<bool>,
    /// The project the tab's shell was last seen in at a prompt; a change moves the tab.
    pub seen: Option<Origin>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: GroupId,
    pub name: String,
    pub origin: Option<Origin>,
    pub collapsed: bool,
}

impl Group {
    /// Its name as shown: Home's default name follows the language, whichever one named it.
    pub fn shown_name(&self) -> &str {
        const HOME: crate::i18n::Key = crate::i18n::Key::named(crate::i18n::KEYS, "groups.home");
        let i18n = &crate::i18n::I18N;
        let default = (0..i18n.locales().len()).any(|l| i18n.text_in(l, HOME) == self.name);
        if self.origin == Some(Origin::Home) && default {
            i18n.text(HOME)
        } else {
            &self.name
        }
    }
}

/// A group as the session layout saves it, in order; tabs refer to it by position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedGroup {
    pub name: String,
    pub origin: Option<Origin>,
    pub collapsed: bool,
}

/// The group being renamed in the sidebar and its field.
pub struct Rename {
    pub id: GroupId,
    pub edit: TextEdit,
    /// Whether the field has had focus; losing it afterwards ends the rename.
    pub(crate) seen: bool,
}

#[derive(Default)]
pub struct Groups {
    list: Vec<Group>,
    last: GroupId,
    pub renaming: Option<Rename>,
}

impl Groups {
    pub fn list(&self) -> &[Group] {
        &self.list
    }

    pub fn get(&self, id: GroupId) -> Option<&Group> {
        self.list.iter().find(|g| g.id == id)
    }

    pub(crate) fn get_mut(&mut self, id: GroupId) -> Option<&mut Group> {
        self.list.iter_mut().find(|g| g.id == id)
    }

    /// Makes a group, after `after` when given, else last.
    pub fn add(&mut self, name: String, origin: Option<Origin>, after: Option<GroupId>) -> GroupId {
        self.last += 1;
        let rank = Origin::rank(origin.as_ref());
        let group = Group {
            id: self.last,
            name,
            origin,
            collapsed: false,
        };
        // Repositories first, then Home, then hosts; a new group goes last of its kind.
        let at = after
            .and_then(|a| self.list.iter().position(|g| g.id == a))
            .map_or_else(
                || {
                    self.list
                        .iter()
                        .position(|g| Origin::rank(g.origin.as_ref()) > rank)
                        .unwrap_or(self.list.len())
                },
                |i| i + 1,
            );
        self.list.insert(at, group);
        self.last
    }

    /// The group made for `origin`, made now when there is none.
    pub fn for_origin(&mut self, origin: Origin) -> GroupId {
        match self.list.iter().find(|g| g.origin.as_ref() == Some(&origin)) {
            Some(g) => g.id,
            None => self.add(origin.name(), Some(origin), None),
        }
    }

    /// A name no group has yet: `base`, else `base 2`, `base 3`…
    pub fn fresh_name(&self, base: &str) -> String {
        let taken = |n: &str| self.list.iter().any(|g| g.name == n);
        (1..)
            .map(|k| {
                if k == 1 {
                    base.to_string()
                } else {
                    format!("{base} {k}")
                }
            })
            .find(|n| !taken(n))
            .unwrap_or_default()
    }

    pub fn rename(&mut self, id: GroupId, name: &str) {
        let name = name.trim();
        if let Some(g) = self.get_mut(id).filter(|_| !name.is_empty()) {
            g.name = name.to_string();
        }
    }

    pub fn toggle(&mut self, id: GroupId) {
        if let Some(g) = self.get_mut(id) {
            g.collapsed = !g.collapsed;
        }
    }

    /// Puts every tab without a group into the group for its project, moves a tab whose shell
    /// reported another project at a prompt (unless the user put it in a group of their own), and
    /// drops the groups no tab is in. True when anything changed.
    pub fn sync(&mut self, tabs: &mut [Tab]) -> bool {
        let mut changed = false;
        for tab in tabs.iter_mut() {
            let origin = Origin::of(tab);
            if self.get(tab.group.id).is_none() {
                tab.group.id = self.for_origin(origin.clone());
                tab.group.seen = Some(origin);
                changed = true;
                continue;
            }
            // Only at a prompt: a command that runs elsewhere does not move its tab.
            let settled = tab.place.cwd.is_some() && !tab.activity().running;
            if !settled || tab.group.seen.as_ref() == Some(&origin) {
                continue;
            }
            let moved = tab.group.seen.is_some();
            tab.group.seen = Some(origin.clone());
            let own = self.get(tab.group.id).is_some_and(|g| g.origin.is_none());
            if moved && !own {
                let to = self.for_origin(origin);
                if to != tab.group.id {
                    tab.group.id = to;
                    changed = true;
                }
            }
        }
        let before = self.list.len();
        self.list.retain(|g| tabs.iter().any(|t| t.group.id == g.id));
        if let Some(r) = &self.renaming
            && self.get(r.id).is_none()
        {
            self.renaming = None;
        }
        changed || self.list.len() != before
    }

    /// The groups in order with their tabs' indices, in the tabs' order. Tabs without a known
    /// group come last, under id 0.
    pub fn arrange(&self, tabs: &[Tab]) -> Vec<(GroupId, Vec<usize>)> {
        let mut out: Vec<(GroupId, Vec<usize>)> = self
            .list
            .iter()
            .map(|g| {
                let ids = (0..tabs.len()).filter(|&i| tabs[i].group.id == g.id).collect();
                (g.id, ids)
            })
            .filter(|(_, ids): &(GroupId, Vec<usize>)| !ids.is_empty())
            .collect();
        let loose: Vec<usize> = (0..tabs.len())
            .filter(|&i| self.get(tabs[i].group.id).is_none())
            .collect();
        if !loose.is_empty() {
            out.push((0, loose));
        }
        out
    }

    /// The tabs' indices in the order the window shows them: group by group while tabs are
    /// grouped, else as they were opened. The sidebar and the top tabs both draw this order,
    /// and ⌘1–⌘9 and ⌘⇧[ ⌘⇧] step through it.
    pub fn order(&self, tabs: &[Tab], grouped: bool) -> Vec<usize> {
        if grouped {
            self.arrange(tabs).into_iter().flat_map(|(_, ids)| ids).collect()
        } else {
            (0..tabs.len()).collect()
        }
    }

    /// The groups for the session layout, and each tab's group as a position among them.
    pub fn saved(&self, tabs: &[Tab]) -> (Vec<SavedGroup>, Vec<Option<usize>>) {
        let groups = self
            .list
            .iter()
            .map(|g| SavedGroup {
                name: g.name.clone(),
                origin: g.origin.clone(),
                collapsed: g.collapsed,
            })
            .collect();
        let members = tabs
            .iter()
            .map(|t| self.list.iter().position(|g| g.id == t.group.id))
            .collect();
        (groups, members)
    }

    /// Puts back saved groups, and each tab into the one at its position.
    pub fn restore(&mut self, saved: Vec<SavedGroup>, tabs: &mut [Tab], members: &[Option<usize>]) {
        self.list.clear();
        let ids: Vec<GroupId> = saved
            .into_iter()
            .map(|g| {
                let id = self.add(g.name, g.origin, None);
                if g.collapsed {
                    self.toggle(id);
                }
                id
            })
            .collect();
        for (tab, at) in tabs.iter_mut().zip(members) {
            tab.group.id = at.and_then(|at| ids.get(at).copied()).unwrap_or(0);
        }
        self.sync(tabs);
    }
}

/// Moves `v[from]` so it sits before what was `v[before]` (to the end with `None`), and returns
/// where the item at each old index went.
pub(crate) fn shift<T>(v: &mut Vec<T>, from: usize, before: Option<usize>) -> impl Fn(usize) -> usize + use<T> {
    let n = v.len();
    let mut to = before.unwrap_or(n).min(n);
    if to > from {
        to -= 1;
    }
    let item = v.remove(from);
    v.insert(to, item);
    move |i| {
        if i == from {
            to
        } else if from < to && i > from && i <= to {
            i - 1
        } else if to < from && i >= to && i < from {
            i + 1
        } else {
            i
        }
    }
}

#[cfg(test)]
mod tests;
