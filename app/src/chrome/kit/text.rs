//! The two text styles of the chrome: the system UI face and the monospace face.

use rune::{Family, TextStyle};

const UI_FAMILY: &str = "System Font, .SF NS, Helvetica Neue";

/// The system UI face at `size` and `weight`.
pub fn ui(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).family(Family::Named(UI_FAMILY))
}

/// The monospace face at `size` and `weight`.
pub fn mono(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).family(Family::Mono)
}
