//! Pure data shared by the pane tree and its users: ids, rects, split directions, dividers.

/// A pane's id, unique within its tab.
pub type PaneId = u32;

/// Thickness in points of the line between two panes.
pub const DIVIDER: f32 = 1.0;
/// Space between a pane's sides and its grid.
pub const PAD_X: f32 = crate::chrome::PAD_X;
/// Space between a pane's caption (or top edge) and its grid, and under the grid.
pub const PAD_Y: f32 = crate::chrome::PAD_Y;
/// How far one resize step moves a divider, as a share of the split.
pub const STEP: f32 = 0.05;
/// The smallest share of a split either side keeps.
pub(super) const MIN_RATIO: f32 = 0.1;

/// Where a split puts the new pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Split {
    /// Side by side, the new pane on the right.
    Right,
    /// Top and bottom, the new pane below.
    Down,
}

/// A direction to move focus or a divider in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Dir {
    /// The split whose divider moves along this direction.
    pub(super) fn split(self) -> Split {
        match self {
            Dir::Left | Dir::Right => Split::Right,
            Dir::Up | Dir::Down => Split::Down,
        }
    }

    /// Whether the direction points toward the second side of a split.
    pub(super) fn forward(self) -> bool {
        matches!(self, Dir::Right | Dir::Down)
    }
}

/// `[x, y, w, h]` in points.
pub type Rect = [f32; 4];

/// The line between the two sides of a split, where a drag resizes them.
#[derive(Debug, Clone, PartialEq)]
pub struct Divider {
    /// Which split, as a path from the root (see [`Layout::set_ratio`]).
    pub path: Vec<bool>,
    pub split: Split,
    pub rect: Rect,
    /// The room the two sides share, in points along the split.
    pub room: f32,
    pub ratio: f32,
}
