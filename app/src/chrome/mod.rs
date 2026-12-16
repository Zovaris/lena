//! The window chrome: the tab bar across the top, under the macOS window buttons, and the
//! status bar along the bottom. The terminal grid fills what they leave.

pub mod statusbar;
pub mod tabbar;

use rune::{Family, TextStyle, Titlebar};

/// Height of the tab bar, which is also the window's titlebar.
pub const TOP: f32 = 38.0;
/// Height of the status bar.
pub const BOTTOM: f32 = 24.0;
/// Room left around the terminal grid.
pub const PAD: f32 = 6.0;
/// Where the close button's top-left sits, centring the 14 pt buttons in the bar.
const LIGHTS: (f32, f32) = (14.0, (TOP - 14.0) / 2.0);
/// Space kept clear after the zoom button before the first tab.
const AFTER_LIGHTS: f32 = 12.0;

pub fn titlebar() -> Titlebar {
    Titlebar::new(TOP).traffic_lights(LIGHTS.0, LIGHTS.1)
}

fn font(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).family(Family::Mono)
}
