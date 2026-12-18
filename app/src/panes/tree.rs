//! The layout tree's nodes and the geometry over them.

use super::*;
use crate::theme::{cell_h, cell_w};

/// The layout tree: a pane, or two subtrees split side by side or top and bottom.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Node {
    Leaf(PaneId),
    Pair {
        split: Split,
        /// The first side's share of the room.
        ratio: f32,
        a: Box<Node>,
        b: Box<Node>,
    },
}

impl Node {
    pub(super) fn first(&self) -> PaneId {
        match self {
            Node::Leaf(id) => *id,
            Node::Pair { a, .. } => a.first(),
        }
    }

    pub(super) fn ids(&self, out: &mut Vec<PaneId>) {
        match self {
            Node::Leaf(id) => out.push(*id),
            Node::Pair { a, b, .. } => {
                a.ids(out);
                b.ids(out);
            }
        }
    }

    #[cfg(test)]
    pub(super) fn leaves(&self, out: &mut Vec<PaneId>) {
        match self {
            Node::Leaf(id) => out.push(*id),
            Node::Pair { a, b, .. } => {
                a.leaves(out);
                b.leaves(out);
            }
        }
    }

    /// The path to `id`: false for the first side of each split on the way, true for the second.
    pub(super) fn path(&self, id: PaneId, path: &mut Vec<bool>) -> bool {
        match self {
            Node::Leaf(leaf) => *leaf == id,
            Node::Pair { a, b, .. } => {
                for (side, node) in [(false, a), (true, b)] {
                    path.push(side);
                    if node.path(id, path) {
                        return true;
                    }
                    path.pop();
                }
                false
            }
        }
    }

    pub(super) fn at_mut(&mut self, path: &[bool]) -> Option<&mut Node> {
        match (path.split_first(), self) {
            (None, node) => Some(node),
            (Some((side, rest)), Node::Pair { a, b, .. }) => if *side { b } else { a }.at_mut(rest),
            (Some(_), Node::Leaf(_)) => None,
        }
    }

    pub(super) fn layout(
        &self,
        r: Rect,
        path: &mut Vec<bool>,
        panes: &mut Vec<(PaneId, Rect)>,
        dividers: &mut Vec<Divider>,
    ) {
        match self {
            Node::Leaf(id) => panes.push((*id, r)),
            Node::Pair { split, ratio, a, b } => {
                let [x, y, w, h] = r;
                let room = match split {
                    Split::Right => w,
                    Split::Down => h,
                } - DIVIDER;
                let first = (room * ratio).round().clamp(0.0, room.max(0.0));
                let (ra, line, rb) = match split {
                    Split::Right => (
                        [x, y, first, h],
                        [x + first, y, DIVIDER, h],
                        [x + first + DIVIDER, y, room - first, h],
                    ),
                    Split::Down => (
                        [x, y, w, first],
                        [x, y + first, w, DIVIDER],
                        [x, y + first + DIVIDER, w, room - first],
                    ),
                };
                dividers.push(Divider {
                    path: path.clone(),
                    split: *split,
                    rect: line,
                    room,
                    ratio: *ratio,
                });
                path.push(false);
                a.layout(ra, path, panes, dividers);
                path.pop();
                path.push(true);
                b.layout(rb, path, panes, dividers);
                path.pop();
            }
        }
    }
}

/// Finds the split whose sides start with panes `a` and `b`, writing its path to `out`.
pub(super) fn find_pair(node: &Node, a: PaneId, b: PaneId, out: &mut Vec<bool>) -> bool {
    let Node::Pair { a: na, b: nb, .. } = node else {
        return false;
    };
    if na.first() == a && nb.first() == b {
        return true;
    }
    for (side, child) in [(false, na), (true, nb)] {
        out.push(side);
        if find_pair(child, a, b, out) {
            return true;
        }
        out.pop();
    }
    false
}

/// The grid that fits a pane of `w` × `h` points under its caption and inside its padding.
pub fn cells([_, _, w, h]: Rect) -> (u16, u16) {
    let w = w - 2.0 * PAD_X;
    let h = h - 2.0 * PAD_Y - crate::theme::caption_h();
    (
        ((w / cell_w()).max(0.0) as u16).max(2),
        ((h / cell_h()).max(0.0) as u16).max(1),
    )
}
