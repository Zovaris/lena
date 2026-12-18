//! Panes split inside one tab.

use super::{BASICS, GIT_STATUS, IDLE, scene, sh};
use crate::panes::Split;
use crate::{SIZE, State, area_with, vt};

/// Three panes: the basics on the left, a prompt over an idle shell on the right, the top one
/// focused so the other two are dimmed.
pub fn split_scene(s: &mut State) {
    scene(s, BASICS);
    let tab = &mut s.tabs[0];
    tab.split(Split::Right, None);
    tab.argv = sh(GIT_STATUS);
    tab.split(Split::Down, None);
    tab.argv = sh(IDLE);
    tab.layout.focus = 1;
    tab.fit(
        area_with(SIZE, s.sidebar, s.settings.status_bar, false),
        vt::DEFAULT_SCALE,
    );
}
