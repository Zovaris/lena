//! The system monitor.

use super::chrome_scene;
use crate::State;
use crate::panes::{Split, Tool};
use crate::settings::SystemLayout;
use crate::sysmon::{Page, fixture, ports};

/// The snapshot scene: the monitor zoomed over the chrome scene's first tab, its readings in
/// a strip, on a fixed minute of readings.
pub fn strip_scene(s: &mut State) {
    chrome_scene(s);
    s.open_tool(Tool::System, Split::Right);
    s.tabs[s.active].layout.zoomed = true;
    s.sidebar = false;
    let tabs: Vec<_> = s.tabs.iter().map(|t| t.id).collect();
    s.monitor = fixture(&tabs);
}

/// The strip scene with the readings in a rail.
pub fn rail_scene(s: &mut State) {
    strip_scene(s);
    s.settings.system_layout = SystemLayout::Rail;
}

/// The strip scene on the ports page, a forgotten server selected.
pub fn ports_scene(s: &mut State) {
    strip_scene(s);
    s.monitor.page = Page::Ports;
    s.monitor.port_selected = Some((3820, ports::Proto::Tcp, 8000));
}
