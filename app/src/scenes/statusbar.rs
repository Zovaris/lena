//! The status bar's layouts and its settings section.

use std::time::Duration;

use super::chrome_scene;
use crate::State;
use crate::pr::{self, Checks, Pr};
use crate::settings::{Items, Layout};

/// The snapshot scene with the default parts: the chrome scene with a pull request on the
/// active branch.
pub fn default_scene(s: &mut State) {
    chrome_scene(s);
    if let Some(git) = &mut s.tabs[0].place.git {
        git.pr = Some(Pr {
            number: 212,
            state: pr::State::Open,
            checks: Checks::Passing,
        });
    }
}

/// The Minimal layout's bar: tabs on top, and only its own parts.
pub fn minimal_scene(s: &mut State) {
    default_scene(s);
    s.settings.layout = Layout::Minimal;
    s.sidebar = false;
}

/// Every part switched on in the Full layout's date, the last command failed; the narrow
/// window drops the lowest ranks.
pub fn all_scene(s: &mut State) {
    default_scene(s);
    s.settings.status_items = Items::ALL;
    s.settings.layout = Layout::Full;
    let mut a = s.tabs[0].activity().clone();
    a.failed = Some(crate::activity::Failed {
        command: Some("bun test".into()),
        exit: 1,
        took: Duration::from_secs(12),
    });
    s.tabs[0].set_activity(a);
}

/// Settings → Status bar over the chrome scene.
pub fn settings_scene(s: &mut State) {
    default_scene(s);
    s.overlay = crate::app::Overlay::Settings;
    s.section = crate::chrome::settings_view::Section::StatusBar;
}
