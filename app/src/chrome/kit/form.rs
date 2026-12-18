//! The pieces the settings pages are built from: titled groups, labels and hints, bordered text
//! fields and the buttons beside them.

use rune::{El, Icon, TextEdit, el, icon, row, text, text_input};

use crate::State;
use crate::chrome::ui;
use crate::theme::{color, p};

/// A one-line text field bound to `lens`; Return runs `submit`.
pub fn field(
    key: &'static str,
    placeholder: &'static str,
    edit: &TextEdit,
    lens: fn(&mut State) -> &mut TextEdit,
    submit: fn(&mut State),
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
            .on_submit(move |s: &mut State, _: &mut rune::Tx| submit(s)),
    )
}

/// A field's frame.
pub fn boxed(key: &'static str, input: El) -> El {
    row()
        .key(key)
        .h(30.0)
        .px(8.0)
        .radius(6.0)
        .center_y()
        .border(1.0, color(p().line))
        .focus_within_ring(1.0, 0.0, color(p().accent))
        .child(input)
}

/// A button with a word on it.
pub fn button(key: &'static str, name: &'static str, primary: bool, press: fn(&mut State)) -> El {
    let b = el()
        .key(key)
        .h(30.0)
        .px(12.0)
        .radius(6.0)
        .center()
        .role("button")
        .label(name)
        .on_press(press)
        .child(text(name).font(ui(12.5, 500.0)).color(color(p().fg)));
    if primary {
        b.fill(color(p().hover)).border(1.0, color(p().accent))
    } else {
        b.border(1.0, color(p().line)).hover(color(p().hover))
    }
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

/// A titled group of settings.
/// A group of settings under a small heading.
pub fn group(name: &str, body: El) -> El {
    rune::col().w_full().pt(18.0).gap(8.0).child(label(name)).child(body)
}
