//! The pieces the settings pages are built from: titled groups, labels and hints, and bordered
//! text fields as high as the [buttons](crate::chrome::controls::button) beside them.

use rune::{El, Icon, TextEdit, el, icon, row, text, text_input};

use crate::State;
use crate::chrome::controls::{CONTROL_H, RADIUS};
use crate::chrome::{ask, ui};
use crate::intent::Intent;
use crate::theme::{color, p};

/// A one-line text field bound to `lens`; Return asks for `submit`.
pub fn field(
    key: &'static str,
    placeholder: &'static str,
    edit: &TextEdit,
    lens: fn(&mut State) -> &mut TextEdit,
    submit: Intent,
) -> El {
    boxed(
        key,
        text_input(edit, ui(12.5, 400.0))
            .key(format!("{key}-input"))
            .single_line()
            .grow(1.0)
            .color(color(p().fg))
            .placeholder(placeholder, color(p().faint))
            .label(placeholder)
            .on_edit(lens)
            .on_submit(ask(submit)),
    )
}

/// A field's frame, [`CONTROL_H`] high like a button.
pub fn boxed(key: &'static str, input: El) -> El {
    row()
        .key(key)
        .h(CONTROL_H)
        .px(8.0)
        .radius(RADIUS)
        .center_y()
        .border(1.0, color(p().line))
        // Drawn over the border, inside the box, so no container's clip cuts it.
        .focus_within_ring(1.0, -1.0, color(p().accent))
        .child(input)
}

/// A small square button with an icon, for a row.
pub fn row_button(key: String, name: &'static str, glyph: &'static Icon) -> El {
    el().key(key)
        .w(24.0)
        .h(24.0)
        .radius(5.0)
        .center()
        .hover(color(p().hover))
        .role("button")
        .label(name)
        .help(name)
        .child(icon(glyph, 12.5).color(color(p().faint)))
}

/// A group's title.
pub fn label(t: &str) -> El {
    text(t.to_string()).font(ui(12.0, 600.0)).color(color(p().dim))
}

/// A quiet line of explanation.
pub fn hint(t: &str) -> El {
    text(t.to_string()).font(ui(12.0, 400.0)).color(color(p().faint))
}

/// A group of settings under a small heading.
pub fn group(name: &str, body: El) -> El {
    rune::col().w_full().pt(18.0).gap(8.0).child(label(name)).child(body)
}
