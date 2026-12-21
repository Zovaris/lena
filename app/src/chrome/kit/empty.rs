//! The one template for a panel's empty and error states (Docker, git, pull requests): an icon,
//! a title and what it means in a column at most [`MAX_W`] wide (about 60 characters), centred
//! across the panel a little down from its top, then whatever the state adds below (commands,
//! its action). The panel's key row does not repeat the state's buttons. While the panel still
//! reads what it shows, [`loading`] takes the head's place.

use crate::chrome::tokens::font;
use rune::{El, Icon, ScrollSpec, icon, row, text};

use crate::chrome::{icons, ui};
use crate::theme::{color, p};

/// The widest a state's column gets: about 60 characters of its 12.5-point text.
pub const MAX_W: f32 = 460.0;

/// A state's head: a 20-point icon, its title and what it means, wrapped to the column.
pub fn head(key: &'static str, glyph: &'static Icon, title: &str, body: &str) -> El {
    rune::col()
        .key(key)
        .w_full()
        .gap(8.0)
        .child(icon(glyph, 20.0).color(color(p().dim)).icon_stroke_scale(0.875))
        .child(
            text(title.to_string())
                .font(ui(font::TITLE, 600.0))
                .color(color(p().fg))
                .pt(6.0),
        )
        .child(
            text(body.to_string())
                .font(ui(font::LABEL, 400.0))
                .color(color(p().dim))
                .wrap()
                .w_full()
                .pb(6.0),
        )
}

/// `block` in a column at most [`MAX_W`] wide, centred across a panel `w` by `h` and a little
/// down from its top; it scrolls when the panel is too short.
pub fn centered(block: El, w: f32, h: f32) -> El {
    rune::col()
        .w(w)
        .h(h)
        .pt((h * 0.1).clamp(24.0, 100.0))
        .px(16.0)
        .items_center()
        .scroll(ScrollSpec::default())
        .child(block.w(MAX_W.min(w - 32.0).max(0.0)))
}

/// A panel still reading what it shows: the loader glyph and what it asks, in the faint text.
/// The glyph stands still, so a slow answer draws no frames while it waits.
pub fn loading(key: &'static str, what: &str) -> El {
    row()
        .key(key)
        .gap(8.0)
        .center_y()
        .child(
            icon(&icons::LOADER_CIRCLE, 14.0)
                .color(color(p().faint))
                .icon_stroke_scale(0.875),
        )
        .child(
            text(what.to_string())
                .font(ui(font::LABEL, 400.0))
                .color(color(p().faint))
                .max_lines(1),
        )
}
