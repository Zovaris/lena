//! Where a tab is, as the status bar and the context panel tell it. A terminal pane has its own
//! place, read by the probe from its shell. A native pane (the git view, the system monitor) runs
//! no shell, so it borrows the place of the tab's shell; the git view then says its own
//! repository: the folder it is on, its branch, changes, worktree and pull request.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::path::Path;

use crate::gitview::View;
use crate::gitview::git::Section;
use crate::panes::{Pane, PaneKind};
use crate::probe::{Git, Place};
use crate::tab::Tab;

/// The active pane's place, or for a native pane the one it stands in.
pub fn of(tab: &Tab) -> Cow<'_, Place> {
    let focused = tab.focused();
    match focused.kind {
        PaneKind::Tool(tool) if tool.native() => {
            let shell = shell(tab);
            match (&focused.git, focused.start_in.as_deref()) {
                (Some(view), Some(root)) => Cow::Owned(repository(shell, view, root)),
                _ => Cow::Borrowed(shell),
            }
        }
        _ => Cow::Borrowed(&focused.place),
    }
}

/// The place of the tab's shell: the first terminal pane the probe has seen in a folder, else
/// the first terminal pane, else nowhere.
fn shell(tab: &Tab) -> &Place {
    static NOWHERE: std::sync::OnceLock<Place> = std::sync::OnceLock::new();
    let terminals = || tab.panes.iter().filter(|p| !native(p));
    terminals()
        .find(|p| p.place.cwd.is_some())
        .or_else(|| terminals().next())
        .map_or_else(|| NOWHERE.get_or_init(Place::default), |p| &p.place)
}

fn native(pane: &Pane) -> bool {
    matches!(pane.kind, PaneKind::Tool(tool) if tool.native())
}

/// The git view's repository at `root`, over what the shell's place says of the rest.
fn repository(shell: &Place, view: &View, root: &Path) -> Place {
    let mut place = Place {
        cwd: Some(root.to_path_buf()),
        ..shell.clone()
    };
    let same = shell.git.as_ref().filter(|g| g.root == root);
    if !view.loaded {
        place.git = same.cloned();
        return place;
    }
    let files = &view.status.files;
    let changed = files
        .iter()
        .filter(|f| f.section != Section::Untracked)
        .map(|f| f.path.as_str())
        .collect::<BTreeSet<_>>()
        .len() as u32;
    let untracked = view.status.count(Section::Untracked) as u32;
    let repo = same.map(|g| g.repo.clone()).unwrap_or_else(|| {
        root.file_name()
            .map_or_else(|| root.display().to_string(), |n| n.to_string_lossy().into_owned())
    });
    let branch = view.status.branch.clone().unwrap_or_else(|| view.status.oid.clone());
    place.git = Some(Git {
        branch,
        dirty: !files.is_empty(),
        changed,
        untracked,
        root: root.to_path_buf(),
        repo,
        worktree: view.worktree.clone(),
        ahead_behind: same.and_then(|g| g.ahead_behind),
        pr: view.pr.or_else(|| same.and_then(|g| g.pr)),
    });
    place
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::panes::{Split, Tool};

    fn shell_place() -> Place {
        Place {
            cwd: Some(PathBuf::from("/src/web/app")),
            program: Some("nvim".into()),
            ..Place::default()
        }
    }

    #[test]
    fn a_shell_pane_keeps_its_own_place() {
        let mut tab = Tab::new(Vec::new(), None, (10, 2));
        tab.place = shell_place();
        assert_eq!(*of(&tab), shell_place());
    }

    #[test]
    fn the_system_monitor_borrows_the_tabs_shell() {
        let mut tab = Tab::new(Vec::new(), None, (10, 2));
        tab.place = shell_place();
        tab.open_tool(Tool::System, Split::Right, None);
        assert_eq!(tab.focused().kind, PaneKind::Tool(Tool::System));
        assert_eq!(of(&tab).cwd.as_deref(), Some(Path::new("/src/web/app")));
    }

    #[test]
    fn the_git_view_tells_its_repository() {
        let mut tab = Tab::new(Vec::new(), None, (10, 2));
        tab.place = shell_place();
        tab.open_tool(Tool::GitView, Split::Right, None);
        let pane = tab.focused_mut();
        pane.start_in = Some(PathBuf::from("/src/terminal"));
        pane.git = Some(Box::new(crate::gitview::sample()));
        let place = of(&tab);
        assert_eq!(place.cwd.as_deref(), Some(Path::new("/src/terminal")));
        let git = place.git.as_ref().expect("the view's repository");
        assert_eq!(git.branch, "feat/git-view");
        assert_eq!((git.changed, git.untracked), (5, 1));
        assert_eq!(git.repo, "terminal");
        assert_eq!(git.pr.map(|p| p.number), Some(131));
    }
}
