//! The chrome's design tokens: the few corner radii and type sizes every view draws with.
//! A new view picks from these rather than its own numbers, so the chrome keeps one scale.

/// Corner radii: three steps, plus a pill (half the element's height) for dots and rails.
pub mod radius {
    /// Controls, keycaps, chips and other small pieces.
    pub const SM: f32 = 4.0;
    /// Rows, buttons, fields and cards inside a panel.
    pub const MD: f32 = 6.0;
    /// Panels, sheets, popovers and overlays.
    pub const LG: f32 = 10.0;

    /// The radius that rounds an element `h` high into a pill or, when square, a circle.
    pub const fn pill(h: f32) -> f32 {
        h / 2.0
    }
}

/// Type sizes, in points, for both the UI and the monospace face.
pub mod font {
    /// Captions, keycaps, footnotes and secondary details.
    pub const CAPTION: f32 = 11.5;
    /// Labels, list rows, controls and code in the panels.
    pub const LABEL: f32 = 12.5;
    /// Body text, titles of tabs and the text typed into a search field.
    pub const BODY: f32 = 13.0;
    /// The heading of a page, an overlay or an empty state, and large readings.
    pub const TITLE: f32 = 17.0;
}

/// The system UI face the chrome's text uses.
pub const UI_FAMILY: &str = "System Font, .SF NS, Helvetica Neue";

// The scales grow step by step.
const _: () = assert!(radius::SM < radius::MD && radius::MD < radius::LG);
const _: () = assert!(font::CAPTION < font::LABEL && font::LABEL < font::BODY && font::BODY < font::TITLE);
