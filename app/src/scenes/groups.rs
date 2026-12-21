//! Tab groups in the sidebar.

use super::{IDLE, chrome_scene, sh};
use crate::State;

/// The chrome scene with groups at work: the active tab split three ways (a shell, `docker`
/// and the git view) with its panes listed under it, the worktree's group collapsed with its
/// running command as a spinner, and the downloads folder's group renamed.
pub fn groups_scene(s: &mut State) {
    chrome_scene(s);
    s.active = 0;
    let tab = &mut s.tabs[0];
    let place = tab.place.clone();
    let id = tab.split_running(sh(IDLE), crate::panes::Split::Down, None);
    if let Some(pane) = tab.pane_mut(id) {
        pane.place = crate::probe::Place {
            program: Some("docker".into()),
            command: Some("docker compose logs -f".into()),
            ..place
        };
    }
    s.open_tool(crate::panes::Tool::GitView, crate::panes::Split::Right);
    let mut git = crate::gitview::sample();
    git.focus = crate::gitview::Focus::Files;
    s.tabs[0].focused_mut().git = Some(Box::new(git));
    let tree = s.tabs[3].group.id;
    s.groups.toggle(tree);
    let downloads = s.tabs[4].group.id;
    s.groups.rename(downloads, "Scratch");
}
