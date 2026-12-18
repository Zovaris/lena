//! The native git view.

use super::chrome_scene;
use crate::panes::{Split, Tool};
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
