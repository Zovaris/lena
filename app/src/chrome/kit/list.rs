//! One look for the selected, hovered and resting rows of every list: the palette, the hub,
//! the settings' sections, the sidebar's tabs, the connect sheet and the git, Docker and system
//! panels. A selected row is filled
//! with `picked` and carries the chrome's blue mark at its start, so it stands out by more than
//! its fill; any other row lights up under the pointer.

use rune::{El, el};

use crate::chrome::tokens::radius;
use crate::theme::{Rgb, color, p};

/// The width of the mark at a selected row's start.
pub const MARK_W: f32 = 3.0;

/// `row`, `h` points high, as a list row that is `selected` or not.
pub fn row_state(row: El, selected: bool, h: f32) -> El {
    if selected {
        row.fill(color(p().picked)).child(mark(h))
    } else {
        row.hover(color(p().hover))
    }
}

/// `row` as the choice of a list that does not have the keyboard, while the arrows move in the
/// list beside it: a quieter fill and no mark, so one row at a time says where the keys go.
pub fn held(row: El) -> El {
    row.fill(color(p().raised))
}

/// The blue mark at the start of a selected row `h` points high: a pill a half of its height,
/// centered, kept clear of the row's rounded corners.
pub fn mark(h: f32) -> El {
    let len = (h / 2.0).max(10.0);
    el().absolute(0.0, (h - len) / 2.0)
        .w(MARK_W)
        .h(len)
        .radius(radius::pill(MARK_W))
        .fill(color(crate::theme::chrome().brand))
        .inert()
}

/// The color of text on a row: `fg` on a selected one, which is the only ink `picked` holds,
/// and `rest` on any other.
pub fn ink(selected: bool, rest: Rgb) -> Rgb {
    if selected { p().fg } else { rest }
}

/// A status color on a row: kept on a selected one while it reads there, else `fg`, so it can
/// only repeat what a sign, a letter or a word already says.
pub fn status_ink(selected: bool, status: Rgb) -> Rgb {
    if selected {
        crate::theme::readable(status, p().picked, 4.5)
    } else {
        status
    }
}
