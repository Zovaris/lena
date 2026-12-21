//! Tests of the window as a whole, drawn headless with the scenes.

mod git_view;
mod intents;
mod motion;
mod mouse;
mod overlays;
mod panels;
mod settings_dialog;
mod source_lints;
mod splits;
mod tab_moves;
mod tabs;
mod toasts;
mod updates;
mod window;

use super::*;
use crate::scenes::*;
use rune::{Env, Runtime};

fn frame(scene: fn(&mut State)) -> Runtime<State> {
    let mut state = init();
    scene(&mut state);
    frame_with(state)
}

fn frame_with(state: State) -> Runtime<State> {
    frame_sized(state, SIZE)
}

/// [`frame_with`] in a window of `size`, for pages taller than the default window.
fn frame_sized(state: State, size: (f32, f32)) -> Runtime<State> {
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, view, size, env);
    let mut insets = rune::ChromeInsets::default();
    insets.leading = zoom_button()[0] + zoom_button()[2];
    insets.height = chrome::TOP;
    rt.set_chrome_insets(insets);
    rt.frame(0.0);
    rt
}

/// A git scene at the size `cargo xtask snapshot` draws it.
fn git_frame(scene: &str) -> Runtime<State> {
    let mut state = init();
    git_scene(&mut state, scene);
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, view, (1600.0, 900.0), env);
    rt.frame(0.0);
    rt
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is presented")).0
}

/// Where macOS draws the zoom button for the app's titlebar.
fn zoom_button() -> [f32; 4] {
    window_buttons()[2]
}

/// Where macOS draws the three window buttons.
fn window_buttons() -> [[f32; 4]; 3] {
    let (x, y) = chrome::titlebar().traffic_lights_origin().unwrap();
    let chrome = rune::Chrome {
        full_size_content: true,
        traffic_lights: Some((x, y)),
        drag_regions: true,
    };
    chrome.traffic_light_rects().unwrap()
}

/// The chrome scene with one more tab in the first repository, opened last: it shows third
/// of that group, before the other groups.
fn interleaved(s: &mut State) {
    chrome_scene(s);
    let mut tab = Tab::new(Vec::new(), None, grid_size(SIZE, true));
    tab.place = s.tabs[1].place.clone();
    s.tabs.push(tab);
    s.groups.sync(&mut s.tabs);
}
