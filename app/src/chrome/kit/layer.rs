//! What every overlay shares: the scrim over the window behind it, the panel's border and shadow,
//! and how both come and go. Opened from the keyboard they appear at once (the key handler's
//! commit is instant); opened with a click the scrim fades in and the panel rises from 98%.

use rune::{Color, El, Transition, el};

use crate::theme::{color, p};

/// The overlays' motion, kept short so a click still answers at once.
pub mod motion {
    use rune::tok::motion::{CSS_ENTER, CSS_EXIT};
    use rune::{Curve, Easing, Spring};

    /// A panel opening: 150 ms ease-out.
    pub const ENTER: Curve = CSS_ENTER;
    /// A panel closing: 110 ms ease-in.
    pub const EXIT: Curve = CSS_EXIT;
    /// The scrim's fade in: 120 ms, linear.
    pub const SCRIM: Curve = Curve::Tween {
        duration: 0.12,
        easing: Easing::LINEAR,
    };
    /// A hover fill arriving and leaving.
    pub const HOVER_IN: Spring = Spring::new(0.1, 0.0);
    pub const HOVER_OUT: Spring = Spring::new(0.15, 0.0);
    /// A switch's knob and track answering a click.
    pub const SWITCH: Spring = Spring::new(0.15, 0.0);
}

/// The scrim's color: dim enough that the window behind recedes and its text no longer reads
/// as part of the overlay, as a macOS sheet dims its window.
pub fn scrim_color() -> Color {
    if p().light {
        Color::srgb_u8(20, 24, 28).alpha(0.22)
    } else {
        Color::srgb_u8(0, 0, 0).alpha(0.48)
    }
}

/// A scrim keyed `key` over the whole window.
pub fn scrim(key: &'static str) -> El {
    el().key(key)
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(scrim_color())
        .transition(Transition::opacity())
        .transition_motion(motion::SCRIM, motion::EXIT)
}

/// An overlay's panel: its hairline, its shadow, and its entrance from 98%.
pub fn panel(body: El) -> El {
    let shadow = if p().light { 0.18 } else { 0.45 };
    body.border(1.0, color(p().line2))
        .shadow(24.0, 64.0, Color::srgb_u8(0, 0, 0).alpha(shadow))
        .transition(Transition::scale(0.98))
        .transition_motion(motion::ENTER, motion::EXIT)
}

/// A focus ring: the chrome's blue at 45%.
pub fn focus_color() -> Color {
    color(crate::theme::chrome().brand).alpha(0.45)
}
