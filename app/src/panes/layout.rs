//! A tab's pane layout: splitting, closing, focus, resize, zoom and rotation.

use std::borrow::Cow;

use super::*;

/// The pane tree of a tab, which pane has focus, whether it is zoomed to fill the tab, and the
/// pane kept out of sight (the hidden drawer), whose sibling takes its room.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub(super) root: Node,
    pub focus: PaneId,
    pub zoomed: bool,
    pub hidden: Option<PaneId>,
    pub(super) next: PaneId,
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            root: Node::Leaf(0),
            focus: 0,
            zoomed: false,
            hidden: None,
            next: 1,
        }
    }
}

impl Layout {
    /// The panes in order, first sides first.
    #[cfg(test)]
    pub fn ids(&self) -> Vec<PaneId> {
        let mut out = Vec::new();
        self.root.leaves(&mut out);
        out
    }

    /// The layout as one line of words, for saving it: focus, next id, zoomed, hidden pane (`-`
    /// for none), then the tree in prefix order (`L<id>`, or `R`/`D`, the ratio and both sides).
    pub fn encode(&self) -> String {
        fn node(n: &Node, out: &mut Vec<String>) {
            match n {
                Node::Leaf(id) => out.push(format!("L{id}")),
                Node::Pair { split, ratio, a, b } => {
                    out.push(if *split == Split::Right { "R" } else { "D" }.into());
                    out.push(format!("{ratio}"));
                    node(a, out);
                    node(b, out);
                }
            }
        }
        let mut out = vec![
            self.focus.to_string(),
            self.next.to_string(),
            u8::from(self.zoomed).to_string(),
            self.hidden.map_or("-".into(), |h| h.to_string()),
        ];
        node(&self.root, &mut out);
        out.join(" ")
    }

    /// A layout [`Self::encode`] wrote; `None` when the line is not one.
    pub fn decode(line: &str) -> Option<Layout> {
        fn node<'a>(words: &mut impl Iterator<Item = &'a str>, depth: usize) -> Option<Node> {
            if depth > 64 {
                return None;
            }
            let word = words.next()?;
            if let Some(id) = word.strip_prefix('L') {
                return Some(Node::Leaf(id.parse().ok()?));
            }
            let split = match word {
                "R" => Split::Right,
                "D" => Split::Down,
                _ => return None,
            };
            let ratio: f32 = words.next()?.parse().ok()?;
            Some(Node::Pair {
                split,
                ratio: ratio.clamp(MIN_RATIO, 1.0 - MIN_RATIO),
                a: Box::new(node(words, depth + 1)?),
                b: Box::new(node(words, depth + 1)?),
            })
        }
        let mut words = line.split_whitespace();
        let focus = words.next()?.parse().ok()?;
        let next = words.next()?.parse().ok()?;
        let zoomed = words.next()? == "1";
        let hidden = match words.next()? {
            "-" => None,
            h => Some(h.parse().ok()?),
        };
        let root = node(&mut words, 0)?;
        if words.next().is_some() {
            return None;
        }
        let mut ids = Vec::new();
        root.ids(&mut ids);
        let mut unique = ids.clone();
        unique.sort_unstable();
        unique.dedup();
        if unique.len() != ids.len() || !ids.contains(&focus) || ids.iter().any(|id| *id >= next) {
            return None;
        }
        Some(Layout {
            root,
            focus,
            zoomed,
            hidden: hidden.filter(|h| ids.contains(h)),
            next,
        })
    }

    /// Every pane in the tree, the hidden one included.
    pub fn all(&self) -> Vec<PaneId> {
        let mut out = Vec::new();
        self.root.ids(&mut out);
        out
    }

    /// Splits the focused pane in two, the new pane after it, and focuses the new one.
    pub fn split(&mut self, split: Split) -> PaneId {
        let id = self.next;
        self.next += 1;
        let mut path = Vec::new();
        self.root.path(self.focus, &mut path);
        if let Some(node) = self.root.at_mut(&path) {
            let old = std::mem::replace(node, Node::Leaf(id));
            *node = Node::Pair {
                split,
                ratio: 0.5,
                a: Box::new(old),
                b: Box::new(Node::Leaf(id)),
            };
        }
        self.focus = id;
        self.zoomed = false;
        id
    }

    /// Wraps the whole tree in a split with a new pane on `split`'s side, taking `share` of the
    /// room, and focuses it: the drawer along the bottom of the tab.
    pub fn split_root(&mut self, split: Split, share: f32) -> PaneId {
        let id = self.next;
        self.next += 1;
        let old = std::mem::replace(&mut self.root, Node::Leaf(id));
        self.root = Node::Pair {
            split,
            ratio: (1.0 - share).clamp(MIN_RATIO, 1.0 - MIN_RATIO),
            a: Box::new(old),
            b: Box::new(Node::Leaf(id)),
        };
        self.focus = id;
        self.zoomed = false;
        id
    }

    /// The tree as drawn: without the hidden pane, unless it is the only one.
    pub(super) fn visible(&self) -> Cow<'_, Node> {
        let Some(hidden) = self.hidden else {
            return Cow::Borrowed(&self.root);
        };
        let mut path = Vec::new();
        if !self.root.path(hidden, &mut path) || path.is_empty() {
            return Cow::Borrowed(&self.root);
        }
        let mut root = self.root.clone();
        let side = path.pop().unwrap_or(false);
        if let Some(parent) = root.at_mut(&path)
            && let Node::Pair { a, b, .. } = std::mem::replace(parent, Node::Leaf(hidden))
        {
            *parent = if side { *a } else { *b };
        }
        Cow::Owned(root)
    }

    /// The first pane drawn, for focus to fall back on.
    pub fn first_visible(&self) -> PaneId {
        self.visible().first()
    }

    /// Removes pane `id`, its sibling taking the room; false when it is the last pane, which
    /// stays. Focus moves to the sibling when the closed pane had it.
    pub fn close(&mut self, id: PaneId) -> bool {
        let mut path = Vec::new();
        if !self.root.path(id, &mut path) || path.is_empty() {
            return false;
        }
        let side = path.pop().unwrap_or(false);
        let Some(parent) = self.root.at_mut(&path) else {
            return false;
        };
        let Node::Pair { a, b, .. } = std::mem::replace(parent, Node::Leaf(id)) else {
            return false;
        };
        *parent = if side { *a } else { *b };
        if self.focus == id {
            self.focus = parent.first();
        }
        if self.hidden == Some(id) || self.hidden == Some(self.focus) {
            self.hidden = None;
        }
        self.zoomed = false;
        true
    }

    /// Each visible pane's rectangle inside `area`, and the dividers between them. A zoomed
    /// pane fills the area alone.
    pub fn layout(&self, area: Rect) -> (Vec<(PaneId, Rect)>, Vec<Divider>) {
        if self.zoomed {
            return (vec![(self.focus, area)], Vec::new());
        }
        let (mut panes, mut dividers) = (Vec::new(), Vec::new());
        let root = self.visible();
        root.layout(area, &mut Vec::new(), &mut panes, &mut dividers);
        if self.hidden.is_some() {
            // Paths into the drawn tree differ from the real one, and a divider drag moves the
            // split at its path.
            for d in &mut dividers {
                d.path = self.real_path(&root, &d.path);
            }
        }
        (panes, dividers)
    }

    /// The path in the real tree of the split at `path` in `drawn`, the tree without the hidden
    /// pane: the split whose first pane is the same.
    pub(super) fn real_path(&self, drawn: &Node, path: &[bool]) -> Vec<bool> {
        let mut node = drawn;
        for &side in path {
            if let Node::Pair { a, b, .. } = node {
                node = if side { b } else { a };
            }
        }
        let Node::Pair { a, b, .. } = node else {
            return path.to_vec();
        };
        let (first_a, first_b) = (a.first(), b.first());
        let mut out = Vec::new();
        find_pair(&self.root, first_a, first_b, &mut out);
        out
    }

    /// The pane next to the focused one in `dir`: of those whose edge faces it and that share
    /// some of its side, the nearest, then the one sharing the most.
    pub fn neighbor(&self, dir: Dir) -> Option<PaneId> {
        let mut panes = Vec::new();
        self.visible().layout(
            [0.0, 0.0, 10_000.0, 10_000.0],
            &mut Vec::new(),
            &mut panes,
            &mut Vec::new(),
        );
        let &(_, [fx, fy, fw, fh]) = panes.iter().find(|(id, _)| *id == self.focus)?;
        let overlap = |a0: f32, a1: f32, b0: f32, b1: f32| a1.min(b1) - a0.max(b0);
        panes
            .iter()
            .filter(|(id, _)| *id != self.focus)
            .filter_map(|&(id, [x, y, w, h])| {
                let (gap, shared) = match dir {
                    Dir::Left => (fx - (x + w), overlap(y, y + h, fy, fy + fh)),
                    Dir::Right => (x - (fx + fw), overlap(y, y + h, fy, fy + fh)),
                    Dir::Up => (fy - (y + h), overlap(x, x + w, fx, fx + fw)),
                    Dir::Down => (y - (fy + fh), overlap(x, x + w, fx, fx + fw)),
                };
                (gap >= 0.0 && shared > 0.0).then_some((id, gap, shared))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1).then(b.2.total_cmp(&a.2)))
            .map(|(id, ..)| id)
    }

    /// Moves focus to the neighbor in `dir`, leaving zoom; false when there is none.
    pub fn move_focus(&mut self, dir: Dir) -> bool {
        match self.neighbor(dir) {
            Some(id) => {
                self.focus = id;
                self.zoomed = false;
                true
            }
            None => false,
        }
    }

    /// Moves the divider of the innermost split around the focused pane that runs across
    /// `dir` one step toward `dir`; false when no split does.
    pub fn resize(&mut self, dir: Dir, step: f32) -> bool {
        let mut path = Vec::new();
        self.root.path(self.focus, &mut path);
        for depth in (0..path.len()).rev() {
            if let Some(Node::Pair { split, ratio, .. }) = self.root.at_mut(&path[..depth])
                && *split == dir.split()
            {
                let delta = if dir.forward() { step } else { -step };
                *ratio = (*ratio + delta).clamp(MIN_RATIO, 1.0 - MIN_RATIO);
                return true;
            }
        }
        false
    }

    /// Sets the first side's share of the split at `path`, as a divider drag does.
    pub fn set_ratio(&mut self, path: &[bool], to: f32) {
        if let Some(Node::Pair { ratio, .. }) = self.root.at_mut(path) {
            *ratio = to.clamp(MIN_RATIO, 1.0 - MIN_RATIO);
        }
    }

    /// The share of the split at `path`.
    pub fn ratio(&mut self, path: &[bool]) -> Option<f32> {
        match self.root.at_mut(path)? {
            Node::Pair { ratio, .. } => Some(*ratio),
            Node::Leaf(_) => None,
        }
    }

    /// Zooms the focused pane to fill the tab, or back; false with a single pane.
    pub fn toggle_zoom(&mut self) -> bool {
        if matches!(self.root, Node::Leaf(_)) {
            return false;
        }
        self.zoomed = !self.zoomed;
        true
    }

    /// Moves every shown pane one place along the tree, the last one taking the first's spot;
    /// the splits keep their shape and focus stays on the pane it was on. False with one pane.
    pub fn rotate(&mut self) -> bool {
        fn relabel(node: &mut Node, map: &dyn Fn(PaneId) -> PaneId) {
            match node {
                Node::Leaf(id) => *id = map(*id),
                Node::Pair { a, b, .. } => {
                    relabel(a, map);
                    relabel(b, map);
                }
            }
        }
        let shown: Vec<PaneId> = self.all().into_iter().filter(|id| Some(*id) != self.hidden).collect();
        if shown.len() < 2 {
            return false;
        }
        let next = |id: PaneId| match shown.iter().position(|&s| s == id) {
            Some(i) => shown[(i + shown.len() - 1) % shown.len()],
            None => id,
        };
        relabel(&mut self.root, &next);
        true
    }
}
