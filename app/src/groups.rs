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

use rune::{PopupItem, PopupMenu, TextEdit, Tx};

use crate::State;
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
            Origin::Home => "Home".into(),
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
    seen: bool,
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

    fn get_mut(&mut self, id: GroupId) -> Option<&mut Group> {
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
fn shift<T>(v: &mut Vec<T>, from: usize, before: Option<usize>) -> impl Fn(usize) -> usize + use<T> {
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

/// Whether anything in tab `tab` runs besides an idle shell.
fn busy(tab: &Tab) -> bool {
    tab.panes
        .iter()
        .any(|p| p.place.program.is_some() || p.place.ssh.is_some() || p.activity().running)
}

impl State {
    /// The active tab's group.
    pub(crate) fn current_group(&self) -> GroupId {
        self.tabs[self.active].group.id
    }

    /// Moves tab `i` into group `to`: before tab `before` when given, else after the group's
    /// last tab. The active tab stays active.
    pub(crate) fn move_tab(&mut self, i: usize, to: GroupId, before: Option<usize>) {
        if i >= self.tabs.len() || self.groups.get(to).is_none() || before == Some(i) {
            return;
        }
        self.tabs[i].group.id = to;
        let before = before.or_else(|| {
            let last = (0..self.tabs.len())
                .rev()
                .find(|&t| t != i && self.tabs[t].group.id == to);
            last.map(|t| t + 1)
        });
        let map = shift(&mut self.tabs, i, before);
        self.active = map(self.active);
        self.hovered = None;
        self.groups.sync(&mut self.tabs);
    }

    /// Moves the active tab `by` places along the shown order, without wrapping. Next to a tab
    /// of another group it joins that group, on the far side of that tab.
    pub(crate) fn move_tab_by(&mut self, by: isize) {
        let order = self.order();
        let Some(at) = order.iter().position(|&i| i == self.active) else {
            return;
        };
        let Some(&target) = at.checked_add_signed(by).and_then(|t| order.get(t)) else {
            return;
        };
        let group = self.tabs[target].group.id;
        let before = if by < 0 { target } else { target + 1 };
        self.move_tab(self.active, group, Some(before));
    }

    /// Moves the active tab into a new group named after its folder, right after its old one,
    /// and starts renaming it.
    pub(crate) fn move_to_new_group(&mut self) {
        let old = self.current_group();
        let name = self.groups.fresh_name(&Origin::at(self.tabs[self.active].cwd()).name());
        let id = self.groups.add(name, None, Some(old));
        self.move_tab(self.active, id, None);
        self.start_rename(id);
    }

    /// Opens a tab in a new group, after the current group, and starts renaming the group.
    pub(crate) fn open_tab_in_new_group(&mut self) {
        let old = self.current_group();
        self.open_tab();
        let name = self.groups.fresh_name("New group");
        let id = self.groups.add(name, None, Some(old));
        self.tabs[self.active].group.id = id;
        self.start_rename(id);
    }

    /// Shows the sidebar with group `id`'s name in a field, focused.
    pub(crate) fn start_rename(&mut self, id: GroupId) {
        let Some(group) = self.groups.get(id) else { return };
        let mut edit = TextEdit::new(group.name.clone());
        edit.anchor = 0;
        edit.focus = edit.text.len();
        edit.focused = true;
        self.groups.renaming = Some(Rename { id, edit, seen: false });
        self.sidebar = true;
        self.focus = false;
        if let Some(g) = self.groups.get_mut(id) {
            g.collapsed = false;
        }
    }

    /// Ends the rename, keeping the name typed when `keep`.
    pub(crate) fn finish_rename(&mut self, keep: bool) {
        if let Some(r) = self.groups.renaming.take()
            && keep
        {
            self.groups.rename(r.id, &r.edit.text);
        }
    }

    /// Makes pane `id` of tab `i` the focused one and the tab active.
    pub(crate) fn focus_pane(&mut self, i: usize, id: crate::panes::PaneId) {
        let Some(tab) = self.tabs.get_mut(i) else { return };
        if tab.pane(id).is_none() {
            return;
        }
        if tab.layout.hidden == Some(id) {
            tab.layout.hidden = None;
        }
        if tab.layout.zoomed && tab.layout.focus != id {
            tab.layout.zoomed = false;
        }
        tab.layout.focus = id;
        self.active = i;
    }

    /// Closes every tab in group `id`; the window quits when that was all of them.
    pub(crate) fn close_group(&mut self, id: GroupId, tx: &mut Tx) {
        let mine: Vec<usize> = (0..self.tabs.len()).filter(|&i| self.tabs[i].group.id == id).collect();
        for i in mine.into_iter().rev() {
            if !self.close(i) {
                self.ending = true;
                tx.quit();
                return;
            }
        }
        self.groups.sync(&mut self.tabs);
    }

    /// [`Self::close_group`], after asking when something runs in it.
    pub(crate) fn ask_close_group(&mut self, id: GroupId, tx: &mut Tx) {
        let mine: Vec<&Tab> = self.tabs.iter().filter(|t| t.group.id == id).collect();
        if !mine.iter().any(|t| busy(t)) {
            self.close_group(id, tx);
            return;
        }
        let n = mine.len();
        let title = if n == 1 {
            "Close 1 tab with a running process".to_string()
        } else {
            format!("Close {n} tabs, with running processes")
        };
        let menu = PopupMenu::new().items([PopupItem::new("close", title), PopupItem::new("cancel", "Cancel")]);
        tx.popup_menu(menu, format!("group-close-{id}"), move |s: &mut State, picked, tx| {
            if picked == Some("close") {
                s.close_group(id, tx);
            }
        });
    }
}

/// The chrome scene with groups at work: the active tab split three ways (a shell, `docker`
/// and the git view) with its panes listed under it, the worktree's group collapsed with its
/// running command as a spinner, and the downloads folder's group renamed.
pub(crate) fn scene(s: &mut State) {
    crate::chrome_scene(s);
    s.active = 0;
    let tab = &mut s.tabs[0];
    let place = tab.place.clone();
    let id = tab.split_running(crate::sh(crate::IDLE), crate::panes::Split::Down, None);
    if let Some(pane) = tab.pane_mut(id) {
        pane.place = crate::probe::Place {
            program: Some("docker".into()),
            command: Some("docker compose logs -f".into()),
            ..place
        };
    }
    s.open_tool(crate::panes::Tool::GitView, crate::panes::Split::Right);
    s.tabs[0].focused_mut().git = Some(Box::new(crate::gitview::sample()));
    let tree = s.tabs[3].group.id;
    s.groups.toggle(tree);
    let downloads = s.tabs[4].group.id;
    s.groups.rename(downloads, "Scratch");
}

/// Ends a rename whose field lost focus; true when it did.
pub fn poll(s: &mut State) -> bool {
    let Some(r) = &mut s.groups.renaming else { return false };
    if r.edit.focused {
        r.seen = true;
        return false;
    }
    if r.seen {
        s.finish_rename(true);
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::{Git, Place};

    fn tab(cwd: &str, repo: Option<&str>, ssh: Option<&str>) -> Tab {
        let mut tab = Tab::new(Vec::new(), None, (10, 2));
        tab.place = Place {
            cwd: Some(PathBuf::from(cwd)),
            ssh: ssh.map(Into::into),
            git: repo.map(|root| Git {
                branch: "main".into(),
                dirty: false,
                changed: 0,
                untracked: 0,
                root: PathBuf::from(root),
                repo: "app".into(),
                worktree: None,
                pr: None,
            }),
            ..Place::default()
        };
        tab
    }

    fn names(g: &Groups, tabs: &[Tab]) -> Vec<(String, Vec<usize>)> {
        g.arrange(tabs)
            .into_iter()
            .map(|(id, ids)| (g.get(id).map_or("?".into(), |g| g.name.clone()), ids))
            .collect()
    }

    #[test]
    fn tabs_join_their_project_when_they_open() {
        let mut tabs = vec![
            tab("/src/app", Some("/src/app"), None),
            tab("/tmp", None, None),
            tab("/src/app/ui", Some("/src/app"), None),
            tab("/src/app", Some("/src/app"), Some("web-1")),
        ];
        let mut g = Groups::default();
        assert!(g.sync(&mut tabs));
        assert_eq!(
            names(&g, &tabs),
            [
                ("app".into(), vec![0, 2]),
                ("Home".into(), vec![1]),
                ("web-1".into(), vec![3])
            ]
        );
        assert_eq!(g.order(&tabs, true), [0, 2, 1, 3]);
        assert_eq!(g.order(&tabs, false), [0, 1, 2, 3]);
    }

    #[test]
    fn a_shell_moves_its_tab_at_a_prompt_unless_the_user_grouped_it() {
        let mut tabs = vec![tab("/src/app", Some("/src/app"), None), tab("/tmp", None, None)];
        let mut g = Groups::default();
        g.sync(&mut tabs);
        tabs[1].place = tab("/src/app/ui", Some("/src/app"), None).place.clone();
        tabs[1].set_activity(crate::activity::Activity {
            running: true,
            ..Default::default()
        });
        assert!(!g.sync(&mut tabs), "not while a command runs");
        tabs[1].set_activity(crate::activity::Activity::default());
        assert!(g.sync(&mut tabs), "at the prompt");
        assert_eq!(names(&g, &tabs), [("app".into(), vec![0, 1])], "Home went empty");
        let own = g.add("Mine".into(), None, None);
        tabs[1].group.id = own;
        tabs[1].place = tab("/tmp", None, None).place.clone();
        g.sync(&mut tabs);
        assert_eq!(tabs[1].group.id, own, "a group of the user's keeps its tabs");
    }

    #[test]
    fn home_and_hosts_come_after_the_repositories() {
        let mut tabs = vec![
            tab("/tmp", None, None),
            tab("/src/app", Some("/src/app"), Some("web-1")),
            tab("/src/app", Some("/src/app"), None),
        ];
        let mut g = Groups::default();
        g.sync(&mut tabs);
        let order: Vec<String> = names(&g, &tabs).into_iter().map(|(n, _)| n).collect();
        assert_eq!(order, ["app", "Home", "web-1"]);
    }

    #[test]
    fn empty_groups_go_and_renames_need_a_name() {
        let mut tabs = vec![tab("/a", Some("/a"), None), tab("/b", Some("/b"), None)];
        let mut g = Groups::default();
        g.sync(&mut tabs);
        let b = tabs[1].group.id;
        g.rename(b, "  Backend ");
        assert_eq!(g.get(b).unwrap().name, "Backend");
        g.rename(b, "   ");
        assert_eq!(g.get(b).unwrap().name, "Backend");
        tabs[1].group.id = tabs[0].group.id;
        g.sync(&mut tabs);
        assert_eq!(g.list().len(), 1);
        assert_eq!(g.fresh_name("a"), "a 2");
        assert_eq!(g.fresh_name("New group"), "New group");
    }

    #[test]
    fn groups_save_and_come_back_in_order() {
        let mut tabs = vec![
            tab("/a", Some("/a"), None),
            tab("/b", Some("/b"), None),
            tab("/a", Some("/a"), None),
        ];
        let mut g = Groups::default();
        g.sync(&mut tabs);
        let b = tabs[1].group.id;
        g.rename(b, "Backend");
        g.toggle(b);
        let (saved, members) = g.saved(&tabs);
        assert_eq!(members, [Some(0), Some(1), Some(0)]);
        let mut again: Vec<Tab> = (0..3).map(|_| tab("/elsewhere", None, None)).collect();
        let mut h = Groups::default();
        h.restore(saved, &mut again, &members);
        assert_eq!(names(&h, &again), names(&g, &tabs));
        assert!(h.get(again[1].group.id).unwrap().collapsed);
        for o in [
            Origin::Repo("/x y".into()),
            Origin::Folder("/".into()),
            Origin::Host("h".into()),
            Origin::Home,
        ] {
            assert_eq!(Origin::decode(&o.encode()), Some(o));
        }
    }

    const ENV: rune::Env = rune::Env {
        system_dark: true,
        scale: 2.0,
    };

    fn state() -> State {
        let mut s = crate::init();
        crate::chrome_scene(&mut s);
        s
    }

    fn group_of(s: &State, i: usize) -> String {
        s.groups.get(s.tabs[i].group.id).map_or("?".into(), |g| g.name.clone())
    }

    #[test]
    fn a_new_tab_joins_the_active_tabs_group_right_after_it() {
        let mut s = state();
        s.active = 0;
        s.run(crate::Action::NewTab);
        assert_eq!(s.active, 1);
        assert_eq!(group_of(&s, 1), group_of(&s, 0));
        let order = s.order();
        let at = order.iter().position(|&i| i == 1).unwrap();
        assert_eq!(order[at - 1], 0, "placed after the tab it came from");
        // Its shell goes elsewhere: the tab stays.
        s.tabs[1].place = s.tabs[5].place.clone();
        s.groups.sync(&mut s.tabs);
        assert_eq!(group_of(&s, 1), group_of(&s, 0));
    }

    #[test]
    fn a_new_group_opens_after_the_current_one_and_asks_for_a_name() {
        let mut s = state();
        s.active = 0;
        let groups = s.groups.list().len();
        s.run(crate::Action::NewGroup);
        assert_eq!(s.groups.list().len(), groups + 1);
        assert_eq!(group_of(&s, s.active), "New group");
        assert_eq!(s.groups.list()[1].id, s.current_group(), "right after the first group");
        assert_eq!(s.groups.renaming.as_ref().map(|r| r.id), Some(s.current_group()));
        if let Some(r) = &mut s.groups.renaming {
            r.edit = TextEdit::new("Release");
        }
        s.finish_rename(true);
        assert_eq!(group_of(&s, s.active), "Release");
    }

    #[test]
    fn tabs_move_between_groups_and_empty_groups_go() {
        let mut s = state();
        s.active = 4;
        let docs = s.tabs[4].group.id;
        let app = s.tabs[0].group.id;
        s.move_tab(4, app, Some(0));
        assert_eq!(group_of(&s, s.active), "terminal", "the active tab moved along");
        assert_eq!(s.order()[0], s.active, "before the tab it was dropped on");
        assert!(s.groups.get(docs).is_none(), "its old group was left empty");
        s.move_to_new_group();
        assert_ne!(s.current_group(), app);
        let picker = crate::picker::Picker::groups(&s.groups, s.current_group());
        assert!(picker.matches().iter().any(|i| i.title == "New group"));
        assert!(
            !picker
                .matches()
                .iter()
                .any(|i| i.pick == crate::picker::Pick::Group(Some(s.current_group())))
        );
    }

    #[test]
    fn move_tab_steps_along_the_shown_order_and_crosses_groups() {
        let mut s = state();
        let order = s.order();
        let first = order[0];
        s.active = first;
        let place = |s: &State| s.order().iter().position(|&i| i == s.active).unwrap();
        let title = s.tabs[first].title();
        s.run(crate::Action::MoveTab(-1));
        assert_eq!(place(&s), 0, "the first tab has nowhere further left");
        for step in 1..order.len() {
            s.run(crate::Action::MoveTab(1));
            assert_eq!(place(&s), step);
            assert_eq!(s.tabs[s.active].title(), title, "the same tab moves");
        }
        let last_group = s.tabs[*s.order().last().unwrap()].group.id;
        assert_eq!(s.current_group(), last_group, "it joined the groups it passed");
        s.run(crate::Action::MoveTab(1));
        assert_eq!(place(&s), order.len() - 1, "and stops at the end");
        s.run(crate::Action::MoveTab(-1));
        assert_eq!(place(&s), order.len() - 2);
    }

    #[test]
    fn a_group_closes_with_its_tabs() {
        let mut rt = rune::Runtime::new(state(), crate::view, crate::SIZE, ENV);
        rt.frame(0.0);
        let app = rt.state.tabs[0].group.id;
        // Nothing runs in the downloads folder's tab but docker: closing it asks first.
        let downloads = rt.state.tabs[4].group.id;
        rt.update(|s: &mut State, tx: &mut Tx| s.ask_close_group(downloads, tx));
        rt.frame(0.1);
        assert_eq!(rt.state.tabs.len(), 6, "not before the answer");
        rt.resolve_popup(Some("close")).expect("it asks");
        rt.frame(0.2);
        assert_eq!(rt.state.tabs.len(), 5);
        rt.update(|s: &mut State, tx: &mut Tx| s.close_group(app, tx));
        assert_eq!(rt.state.tabs.len(), 2);
        assert!(rt.state.groups.get(app).is_none());
    }

    #[test]
    fn a_split_tab_lists_its_panes_and_a_press_focuses_one() {
        let mut s = state();
        s.active = 1;
        let first = s.tabs[0].layout.focus;
        s.tabs[0].split(crate::panes::Split::Right, None);
        let mut rt = rune::Runtime::new(s, crate::view, crate::SIZE, ENV);
        rt.frame(0.0);
        assert!(rt.presented("panes-0").is_some(), "a split tab has its toggle");
        assert!(rt.presented("pane-0-0").is_none(), "closed while not active");
        let [x, y, w, h] = rt.presented("panes-0").unwrap().0;
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.1);
        let [x, y, w, h] = rt.presented(&format!("pane-0-{first}")).expect("listed").0;
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.2);
        assert_eq!((rt.state.active, rt.state.tabs[0].layout.focus), (0, first));
    }

    #[test]
    fn a_collapsed_group_shows_its_dots_and_its_active_tab() {
        let mut s = state();
        s.active = 0;
        let ssh = s.tabs[5].group.id;
        let app = s.tabs[0].group.id;
        s.groups.toggle(ssh);
        s.groups.toggle(app);
        let mut rt = rune::Runtime::new(s, crate::view, crate::SIZE, ENV);
        rt.frame(0.0);
        assert!(rt.presented("tab-5").is_none(), "hidden in its collapsed group");
        assert!(rt.presented(&format!("group-unseen-{ssh}")).is_some());
        assert!(rt.presented("tab-0").is_some(), "the active tab stays in sight");
        assert!(
            rt.presented(&format!("group-waiting-{app}")).is_some(),
            "the agent waits"
        );
    }

    #[test]
    fn shifting_keeps_track_of_every_index() {
        let mut v = vec!['a', 'b', 'c', 'd'];
        let map = shift(&mut v, 0, Some(3));
        assert_eq!(v, ['b', 'c', 'a', 'd']);
        assert_eq!((0..4).map(map).collect::<Vec<_>>(), [2, 0, 1, 3]);
        let mut v = vec!['a', 'b', 'c', 'd'];
        let map = shift(&mut v, 3, Some(1));
        assert_eq!(v, ['a', 'd', 'b', 'c']);
        assert_eq!((0..4).map(map).collect::<Vec<_>>(), [0, 2, 3, 1]);
        let mut v = vec!['a', 'b', 'c'];
        let map = shift(&mut v, 0, None);
        assert_eq!(v, ['b', 'c', 'a']);
        assert_eq!(map(0), 2);
    }

    #[test]
    fn the_nearest_git_folder_is_the_project() {
        let root = std::env::temp_dir().join(format!("groups-test-{}", std::process::id()));
        let deep = root.join("crates/core");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        assert_eq!(Origin::at(Some(&deep)), Origin::Repo(root.clone()));
        assert_eq!(
            Origin::at(Some(&deep)).name(),
            root.file_name().unwrap().to_string_lossy()
        );
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(Origin::at(Some(Path::new("/"))), Origin::Home);
    }
}
