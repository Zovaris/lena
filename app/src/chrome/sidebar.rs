//! The sidebar: the tabs one per line, grouped by project. A tab on SSH joins its host's group, a
//! tab in a git work tree joins that work tree's, and any other joins its folder's. Groups and
//! the tabs in them keep the tabs' order; [`order`] is that order flattened. The top strip holds the window buttons and moves the
//! window.

use std::path::PathBuf;

use rune::{El, el, icon, row, text};

use super::{SIDEBAR_W, TOP, activity_mark, icons, keycap, kind_icon, label, mono, preview, ui};
use crate::State;
use crate::tab::{Tab, home};
use crate::theme::{backdrop, color, p};

const ROW_H: f32 = 28.0;

/// What groups tabs together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Project {
    Host(String),
    Repo(PathBuf),
    Folder(Option<PathBuf>),
}

/// A group of tabs and what its header shows.
#[derive(Debug, PartialEq, Eq)]
pub struct Group {
    pub project: Project,
    pub name: String,
    pub branch: Option<String>,
    pub worktree: Option<String>,
    /// Indices into the window's tabs, in order.
    pub tabs: Vec<usize>,
}

fn project(tab: &Tab) -> (Project, String, Option<String>, Option<String>) {
    let place = &tab.place;
    if let Some(host) = &place.ssh {
        return (Project::Host(host.clone()), host.clone(), None, None);
    }
    if let Some(git) = &place.git {
        return (
            Project::Repo(git.root.clone()),
            git.repo.clone(),
            Some(git.branch.clone()),
            git.worktree.clone(),
        );
    }
    let cwd = place.cwd.clone().or_else(|| tab.start_in.clone());
    let name = match &cwd {
        Some(dir) if Some(dir.as_path()) == home().as_deref() => "~".into(),
        Some(dir) => dir.file_name().map_or("/".into(), |n| n.to_string_lossy().into_owned()),
        None => "~".into(),
    };
    (Project::Folder(cwd), name, None, None)
}

/// The window's tabs grouped by project, in order of each group's first tab.
pub fn groups(tabs: &[Tab]) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    for (i, tab) in tabs.iter().enumerate() {
        let (project, name, branch, worktree) = project(tab);
        match out.iter_mut().find(|g| g.project == project) {
            Some(g) => g.tabs.push(i),
            None => out.push(Group {
                project,
                name,
                branch,
                worktree,
                tabs: vec![i],
            }),
        }
    }
    out
}

/// The tabs' indices in the order the window shows them: group by group while tabs are grouped,
/// else as they were opened. The sidebar and the top tabs both draw this order, and ⌘1–⌘9 and
/// ⌘⇧[ ⌘⇧] step through it.
pub fn order(tabs: &[Tab], grouped: bool) -> Vec<usize> {
    if grouped {
        groups(tabs).into_iter().flat_map(|g| g.tabs).collect()
    } else {
        (0..tabs.len()).collect()
    }
}

pub fn view(s: &State) -> El {
    let strip = el().key("sidebar-top").w_full().h(TOP).window_drag();
    let groups: Vec<El> = if s.settings.group_tabs {
        groups(&s.tabs)
            .into_iter()
            .enumerate()
            .map(|(g, group)| group_view(s, g, group))
            .collect()
    } else {
        vec![
            rune::col()
                .w_full()
                .px(8.0)
                .children((0..s.tabs.len()).map(|i| tab_row(s, i))),
        ]
    };
    let new_tab = row()
        .key("new-tab")
        .h(ROW_H)
        .mx(8.0)
        .px(8.0)
        .gap(8.0)
        .radius(6.0)
        .center_y()
        .hover(color(p().hover))
        .label("New tab")
        .on_press(|s: &mut State| s.open_tab())
        .child(icon(&icons::PLUS, 12.0).color(color(p().faint)))
        .child(text("New tab").font(ui(12.0, 400.0)).color(color(p().faint)).grow(1.0))
        .child(keycap("⌘T"));
    rune::col()
        .key("sidebar")
        .w(SIDEBAR_W)
        .h_full()
        .fill(backdrop(p().bar))
        .border_sides([0.0, 1.0, 0.0, 0.0], color(p().line))
        .child(strip)
        .children(groups)
        .child(el().h(4.0))
        .child(new_tab)
        .child(el().grow(1.0).w_full().window_drag())
}

fn group_view(s: &State, g: usize, group: Group) -> El {
    let ssh = matches!(group.project, Project::Host(_));
    let end = if ssh {
        Some(
            row()
                .gap(4.0)
                .center_y()
                .child(icon(&icons::SERVER, 11.0).color(color(p().ssh)))
                .child(text("ssh").font(mono(10.5, 400.0)).color(color(p().ssh))),
        )
    } else {
        group.branch.map(|branch| {
            let label = match &group.worktree {
                Some(wt) => format!("{branch} · {wt}"),
                None => branch,
            };
            row()
                .gap(4.0)
                .center_y()
                .shrink()
                .child(icon(&icons::GIT_BRANCH, 11.0).color(color(p().faint)))
                .child(
                    text(label)
                        .font(mono(10.5, 400.0))
                        .color(color(p().faint))
                        .max_lines(1)
                        .shrink(),
                )
        })
    };
    let header = row()
        .key(format!("group-{g}"))
        .h(24.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .child(
            text(group.name)
                .font(ui(11.5, 600.0))
                .color(color(p().dim))
                .max_lines(1),
        )
        .child(el().grow(1.0))
        .children(end);
    rune::col()
        .w_full()
        .px(8.0)
        .pt(if g == 0 { 0.0 } else { 8.0 })
        .child(header)
        .children(group.tabs.into_iter().map(|i| tab_row(s, i)))
}

fn tab_row(s: &State, i: usize) -> El {
    let tab = &s.tabs[i];
    let active = i == s.active;
    let title = label(tab);
    let panes = tab.panes();
    let split = (panes > 1).then(|| {
        row()
            .gap(4.0)
            .center_y()
            .child(text(panes.to_string()).font(mono(10.5, 400.0)).color(color(p().faint)))
            .child(icon(&icons::LAYOUT_PANEL_LEFT, 11.0).color(color(p().faint)))
    });
    let close = el()
        .key(format!("close-{i}"))
        .w(18.0)
        .h(18.0)
        .radius(4.0)
        .center()
        .hover(color(p().line))
        .group_opacity(0.0, 1.0)
        .label(format!("Close {title}"))
        .on_press(move |s: &mut State, tx: &mut rune::Tx| s.close_or_quit(i, tx))
        .child(icon(&icons::X, 12.0).color(color(p().dim)));
    let mut tab_row = row()
        .key(format!("tab-{i}"))
        .h(ROW_H)
        .pl(8.0)
        .pr(4.0)
        .gap(8.0)
        .radius(6.0)
        .center_y()
        .hover_group()
        .label(title.clone())
        .on_press(move |s: &mut State| s.active = i)
        .child(kind_icon(tab, 14.0, active))
        .child(
            text(title)
                .font(ui(12.5, if active { 500.0 } else { 400.0 }))
                .color(color(if active { p().fg } else { p().dim }))
                .max_lines(1)
                .grow(1.0)
                .shrink(),
        )
        .children(split)
        .children(activity_mark(tab))
        .child(close);
    if let Some(lines) = preview(tab) {
        tab_row = tab_row.help(lines);
    }
    tab_row = if active {
        tab_row.fill(backdrop(s.surface()))
    } else {
        tab_row.hover(color(p().hover))
    };
    tab_row
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::{Git, Place};

    fn tab(cwd: &str, git: Option<(&str, &str, Option<&str>)>, ssh: Option<&str>) -> Tab {
        let mut tab = Tab::new(Vec::new(), None, (10, 2));
        tab.place = Place {
            cwd: Some(PathBuf::from(cwd)),
            program: None,
            command: None,
            ssh: ssh.map(Into::into),
            git: git.map(|(root, branch, worktree)| Git {
                branch: branch.into(),
                dirty: false,
                changed: 0,
                untracked: 0,
                root: PathBuf::from(root),
                repo: "app".into(),
                worktree: worktree.map(Into::into),
            }),
        };
        tab
    }

    #[test]
    fn tabs_group_by_host_then_work_tree_then_folder() {
        let tabs = [
            tab("/src/app", Some(("/src/app", "main", None)), None),
            tab("/tmp", None, None),
            tab("/src/app/ui", Some(("/src/app", "main", None)), None),
            tab("/src/app", Some(("/src/app", "main", None)), Some("web-1")),
            tab("/src/fix", Some(("/src/fix", "fix", Some("fix"))), None),
            tab("/tmp", None, None),
        ];
        let groups = groups(&tabs);
        let summary: Vec<(&str, Vec<usize>)> = groups.iter().map(|g| (g.name.as_str(), g.tabs.clone())).collect();
        assert_eq!(
            summary,
            [
                ("app", vec![0, 2]),
                ("tmp", vec![1, 5]),
                ("web-1", vec![3]),
                ("app", vec![4])
            ]
        );
        assert_eq!(groups[0].branch.as_deref(), Some("main"));
        assert_eq!(groups[3].worktree.as_deref(), Some("fix"));
        assert_eq!(groups[2].branch, None);
        assert_eq!(order(&tabs, true), [0, 2, 1, 5, 3, 4]);
        assert_eq!(order(&tabs, false), [0, 1, 2, 3, 4, 5]);
    }
}
