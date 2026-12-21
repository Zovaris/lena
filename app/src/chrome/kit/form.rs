//! The pieces the settings pages are built from: titled groups, labels and hints, and bordered
//! text fields as high as the [buttons](crate::chrome::controls::button) beside them.

use crate::chrome::tokens::{font, radius};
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
        text_input(edit, ui(font::LABEL, 400.0))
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
        .border(1.0, color(p().edge))
        // Drawn over the border, inside the box, so no container's clip cuts it.
        .focus_within_ring(1.0, -1.0, color(crate::theme::chrome().brand))
        .child(input)
}

/// A small square button with an icon, for a row.
pub fn row_button(key: String, name: &'static str, glyph: &'static Icon) -> El {
    el().key(key)
        .w(24.0)
        .h(24.0)
        .radius(radius::SM)
        .center()
        .hover(color(p().hover))
        .role("button")
        .label(name)
        .help(name)
        .child(icon(glyph, 12.5).color(color(p().faint)))
}

/// A group's title.
pub fn label(t: &str) -> El {
    text(t.to_string()).font(ui(font::LABEL, 600.0)).color(color(p().dim))
}

/// A quiet line of explanation.
pub fn hint(t: &str) -> El {
    text(t.to_string()).font(ui(font::LABEL, 400.0)).color(color(p().faint))
}

/// A group of settings under a small heading.
pub fn group(name: &str, body: El) -> El {
    rune::col().w_full().pt(18.0).gap(8.0).child(label(name)).child(body)
}

/// The room between two [`section`]s of a page.
pub const SECTION_GAP: f32 = 28.0;
/// A row's inset from its group's edges.
pub const ROW_INSET: f32 = 14.0;

/// A section of a page, as System Settings draws one: its title, then its body.
pub fn section(key: &str, name: &str, body: El) -> El {
    rune::col()
        .key(format!("section-{key}"))
        .w_full()
        .gap(10.0)
        .child(text(name.to_string()).font(ui(font::BODY, 600.0)).color(color(p().fg)))
        .child(body)
}

/// Rows in a rounded box filled a step off the page, a hairline between each two.
pub fn inset(key: &str, rows: impl IntoIterator<Item = El>) -> El {
    let pal = p();
    // A step darker than the page in dark mode, a step lighter in light mode, as macOS draws them.
    let toward = if pal.light { [0xff; 3] } else { pal.bar };
    let share = if pal.light { 70 } else { 55 };
    let fill: [u8; 3] =
        std::array::from_fn(|i| ((u16::from(toward[i]) * share + u16::from(pal.bg[i]) * (100 - share)) / 100) as u8);
    rune::col()
        .key(key.to_string())
        .w_full()
        .radius(radius::LG)
        .clip_rounded(10.0)
        .fill(color(fill))
        .border(1.0, color(pal.line))
        .children(rows.into_iter().enumerate().map(|(i, r)| {
            if i == 0 {
                r
            } else {
                r.border_sides([1.0, 0.0, 0.0, 0.0], color(pal.line))
            }
        }))
}

/// A row of an [`inset`] group: `name` and an optional line under it on the left, `end` on the
/// right.
pub fn setting(key: impl Into<String>, name: &'static str, about: Option<&'static str>, end: El) -> El {
    row()
        .key(key.into())
        .w_full()
        .min_h(44.0)
        .px(ROW_INSET)
        .py(8.0)
        .gap(16.0)
        .center_y()
        .child(
            rune::col()
                .grow(1.0)
                .shrink()
                .gap(2.0)
                .child(text(name).font(ui(font::BODY, 400.0)).color(color(p().fg)))
                .children(about.map(|a| {
                    text(a)
                        .font(ui(font::CAPTION, 400.0))
                        .color(color(p().faint))
                        .max_lines(2)
                })),
        )
        .child(end)
}

/// A [`setting`] that is on or off: a press anywhere on the row flips it.
pub fn switch_setting(
    key: impl Into<String>,
    name: &'static str,
    about: Option<&'static str>,
    on: bool,
    flip: Intent,
) -> El {
    setting(key, name, about, crate::chrome::controls::switch(on))
        .role("switch")
        .checked(on)
        .label(name)
        .on_press(ask(flip))
}
