//! The frame the native panels (git, Docker and system) share. On top, the pane's caption
//! names the tool and what it looks at (see `chrome::caption`); in the middle, the panel's own
//! body, or one of the empty and missing-tool states of [`empty`](super::empty); at the foot,
//! this key row: the keys of what has focus on the left, then the panel's status on the right
//! (what it is connected to, how often it refreshes, or the key to every key).

use rune::{AlignContent, El, el, row, text};

use crate::chrome::tokens::font;
use crate::chrome::ui;
use crate::theme::{color, p};

/// The key row's height, the same in every panel.
pub const FOOTER_H: f32 = 28.0;

/// The key row keyed `key`: `keys` (each a [`hint`](super::controls::hint)) from the left,
/// as many whole ones as the pane has room for, and `status` at the right end.
pub fn footer(key: impl Into<String>, keys: impl IntoIterator<Item = El>, status: Option<El>) -> El {
    row()
        .key(key.into())
        .w_full()
        .h(FOOTER_H)
        .px(12.0)
        .gap(14.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
        .fill(color(p().bar))
        .child(
            row()
                .h_full()
                .gap(14.0)
                .shrink()
                .min_w(0.0)
                // A key that does not fit wraps to a second line, which the row clips whole.
                .flex_wrap()
                .align_content(AlignContent::Start)
                .clip_rounded(0.0)
                .children(keys.into_iter().map(|k| row().h(FOOTER_H).center_y().child(k))),
        )
        .child(el().grow(1.0))
        .children(status)
}

/// A panel's status in the key row: a short note in the faint UI text.
pub fn status(note: impl Into<String>) -> El {
    text(note.into())
        .font(ui(font::CAPTION, 400.0))
        .color(color(p().faint))
        .max_lines(1)
}
