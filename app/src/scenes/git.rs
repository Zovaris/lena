//! The native git view.

use super::chrome_scene;
use crate::panes::{Split, Tool};
use crate::pr::Checks;
use crate::{State, gitview};

/// The chrome scene with the native git view zoomed over the first tab, showing `name`'s
/// fixed view (see [`gitview::scene`]).
pub fn git_scene(s: &mut State, name: &str) {
    chrome_scene(s);
    s.open_tool(Tool::GitView, Split::Right);
    let tab = &mut s.tabs[s.active];
    tab.layout.zoomed = true;
    tab.focused_mut().git = Some(Box::new(gitview::scene(name)));
}

/// The chrome scene split in half, a shell on the left and the git view on the right, too narrow
/// for two columns: `name`'s view (see [`gitview::scene`]), with what its list selects open or
/// not.
pub fn split_git_scene(s: &mut State, name: &str, opened: bool) {
    chrome_scene(s);
    s.open_tool(Tool::GitView, Split::Right);
    let mut git = gitview::scene(name);
    git.opened = opened;
    if !opened {
        git.focus = gitview::Focus::Files;
        git.anchor = None;
    }
    s.tabs[s.active].focused_mut().git = Some(Box::new(git));
}

/// The git view in a pane about 240 points wide, its branch's pull request with `checks`.
pub fn narrow_git_scene(s: &mut State, checks: Checks) {
    split_git_scene(s, "git-a", false);
    let tab = &mut s.tabs[s.active];
    tab.layout.set_ratio(&[], 0.67);
    if let Some(git) = tab.focused_mut().git.as_mut()
        && let Some(pr) = &mut git.pr
    {
        pr.checks = checks;
    }
}
