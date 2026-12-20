//! The Docker panel.

use super::{IDLE, scene};
use crate::panes::{Split, Tool};
use crate::{SIZE, State, area_with, docker, vt};

/// The Docker panel zoomed over a shell, showing `d`.
pub fn docker_scene(s: &mut State, d: docker::Docker) {
    scene(s, IDLE);
    let bar = s.status_bar_shown();
    let tab = &mut s.tabs[0];
    tab.open_tool(Tool::Docker, Split::Right, None);
    tab.layout.toggle_zoom();
    tab.fit(area_with(SIZE, s.sidebar, bar, false), vt::DEFAULT_SCALE);
    s.docker = d;
}
