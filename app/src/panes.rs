//! Split panes inside a tab: each pane is one terminal (a shell or a tool panel running a TUI)
//! on its own PTY and terminal thread, and the layout is a binary tree of side-by-side and
//! top/bottom splits over them.

use std::borrow::Cow;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use rune::{GridRow, Waker};

use crate::activity::{Activity, Notice, Tracker};
use crate::copymode::CopyMode;
use crate::find::{self, FindBar};
use crate::links::{self, Link};
use crate::probe::Place;
use crate::quick::Hit;
use crate::selection::{self, Selection};
use crate::settings::DEFAULT_SCROLLBACK;
use crate::tab::{Shaped, chars, empty_row, grid_row, home};
use crate::theme::{Rgb, cell_h, cell_w, p};
use crate::vt::{self, Found, Handle, PlainRow, Scroll, Viewport, WheelInput};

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
const MIN_RATIO: f32 = 0.1;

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
    fn split(self) -> Split {
        match self {
            Dir::Left | Dir::Right => Split::Right,
            Dir::Up | Dir::Down => Split::Down,
        }
    }

    /// Whether the direction points toward the second side of a split.
    fn forward(self) -> bool {
        matches!(self, Dir::Right | Dir::Down)
    }
}

/// A tool panel: an existing TUI run in a pane instead of a shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    /// The native git view (see [`crate::gitview`]), drawn by the app rather than a TUI.
    GitView,
    /// lazygit.
    Git,
    /// The working tree's changes in `hunk`.
    Diff,
    /// The repository's pull requests: `gh dash` when installed, else `gh pr status` and
    /// `gh pr list`.
    PullRequests,
    /// The native Docker panel, drawn by [`crate::docker`] rather than run in a terminal.
    Docker,
    Lazydocker,
    /// The native system monitor, drawn by [`crate::sysmon`] rather than run in a terminal.
    System,
    Btop,
}

/// Says `tool` is missing, with the command that installs it, and waits for Return to close.
fn missing(tool: &str, install: &str) -> String {
    format!(
        "printf '\\033[1m%s is not installed.\\033[0m\\n\\nInstall it with:\\n\\n    %s\\n\\nPress Return to close.' '{tool}' '{install}'; read _; exit"
    )
}

impl Tool {
    /// The script that runs the tool, saying how to install it and waiting when it is not.
    fn script(self) -> String {
        match self {
            Tool::GitView => String::new(),
            Tool::Git => format!(
                "command -v lazygit >/dev/null 2>&1 && exec lazygit; {}",
                missing("lazygit", "brew install lazygit")
            ),
            Tool::Diff => format!(
                "command -v hunk >/dev/null 2>&1 && exec hunk diff; {}",
                missing("hunk", "brew install hunk")
            ),
            Tool::PullRequests => format!(
                "command -v gh >/dev/null 2>&1 || {{ {}; }}; \
                 gh extension list 2>/dev/null | grep -q 'gh-dash' && exec gh dash; \
                 while :; do printf '\\033[H\\033[2J'; gh pr status; echo; gh pr list; \
                 printf '\\nReturn refreshes, q and Return closes. '; read k; [ \"$k\" = q ] && exit; done",
                missing("gh", "brew install gh")
            ),
            Tool::Docker => String::new(),
            Tool::Lazydocker => format!(
                "command -v lazydocker >/dev/null 2>&1 && exec lazydocker; {}",
                missing("lazydocker", "brew install lazydocker")
            ),
            Tool::System | Tool::Btop => format!(
                "command -v btop >/dev/null 2>&1 && exec btop; {}",
                missing("btop", "brew install btop")
            ),
        }
    }

    /// The command line: the script in a login shell, so the tools on the user's `PATH` are found.
    pub fn argv(self) -> Vec<String> {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        vec![shell, "-lc".into(), self.script()]
    }

    /// The tool [`Self::name`] names.
    pub fn from_name(name: &str) -> Option<Tool> {
        [
            Tool::GitView,
            Tool::Git,
            Tool::Diff,
            Tool::PullRequests,
            Tool::Docker,
            Tool::Lazydocker,
            Tool::System,
            Tool::Btop,
        ]
        .into_iter()
        .find(|t| t.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::GitView => "git",
            Tool::Git => "lazygit",
            Tool::Diff => "diff",
            Tool::PullRequests => "pull requests",
            Tool::Docker => "docker",
            Tool::Lazydocker => "lazydocker",
            Tool::System => "system",
            Tool::Btop => "btop",
        }
    }

    /// Whether the app draws the tool itself, so its pane runs no terminal.
    pub fn native(self) -> bool {
        matches!(self, Tool::System | Tool::GitView | Tool::Docker)
    }

    /// Whether the tool works on a repository, and so starts at its top folder.
    pub fn in_repo(self) -> bool {
        matches!(self, Tool::GitView | Tool::Git | Tool::Diff | Tool::PullRequests)
    }
}

/// What a pane runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneKind {
    Shell,
    Tool(Tool),
}

/// The layout tree: a pane, or two subtrees split side by side or top and bottom.
#[derive(Debug, Clone, PartialEq)]
enum Node {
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
    fn first(&self) -> PaneId {
        match self {
            Node::Leaf(id) => *id,
            Node::Pair { a, .. } => a.first(),
        }
    }

    fn ids(&self, out: &mut Vec<PaneId>) {
        match self {
            Node::Leaf(id) => out.push(*id),
            Node::Pair { a, b, .. } => {
                a.ids(out);
                b.ids(out);
            }
        }
    }

    #[cfg(test)]
    fn leaves(&self, out: &mut Vec<PaneId>) {
        match self {
            Node::Leaf(id) => out.push(*id),
            Node::Pair { a, b, .. } => {
                a.leaves(out);
                b.leaves(out);
            }
        }
    }

    /// The path to `id`: false for the first side of each split on the way, true for the second.
    fn path(&self, id: PaneId, path: &mut Vec<bool>) -> bool {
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

    fn at_mut(&mut self, path: &[bool]) -> Option<&mut Node> {
        match (path.split_first(), self) {
            (None, node) => Some(node),
            (Some((side, rest)), Node::Pair { a, b, .. }) => if *side { b } else { a }.at_mut(rest),
            (Some(_), Node::Leaf(_)) => None,
        }
    }

    fn layout(&self, r: Rect, path: &mut Vec<bool>, panes: &mut Vec<(PaneId, Rect)>, dividers: &mut Vec<Divider>) {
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

/// The pane tree of a tab, which pane has focus, whether it is zoomed to fill the tab, and the
/// pane kept out of sight (the hidden drawer), whose sibling takes its room.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    root: Node,
    pub focus: PaneId,
    pub zoomed: bool,
    pub hidden: Option<PaneId>,
    next: PaneId,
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
    fn visible(&self) -> Cow<'_, Node> {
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
    fn real_path(&self, drawn: &Node, path: &[bool]) -> Vec<bool> {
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

/// Finds the split whose sides start with panes `a` and `b`, writing its path to `out`.
fn find_pair(node: &Node, a: PaneId, b: PaneId, out: &mut Vec<bool>) -> bool {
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

/// One terminal: a shell or a tool on its own PTY and terminal thread, the screen rows it last
/// published, its selection, search and scrollback position, its input-method composition, and
/// where the probe last saw it.
pub struct Pane {
    pub id: PaneId,
    pub kind: PaneKind,
    /// Command to run; the login shell when empty.
    pub argv: Vec<String>,
    /// Folder the shell starts in; the app's own when `None`.
    pub start_in: Option<PathBuf>,
    pub term: Option<Handle>,
    /// The server session to attach to when the pane starts, for a pane restored from a saved
    /// layout or the sessions picker.
    pub session: Option<u64>,
    pub cols: u16,
    pub rows: Vec<Rc<GridRow>>,
    /// The rows built for what is on screen, by content, so a row that scrolls keeps its shape.
    pub shaped: Shaped,
    /// The rows as the terminal sent them, redrawn with the highlight while selected.
    pub plain: Vec<PlainRow>,
    /// Each row's characters, one per column, for selecting words and copying.
    pub lines: Vec<Vec<char>>,
    pub selection: Option<Selection>,
    /// Whether the press being dragged is reported to the app instead of selecting.
    pub reporting: bool,
    /// Grid size last asked of the terminal thread.
    pub requested: Cell<(u16, u16)>,
    /// Display scale last told to the terminal thread.
    pub scale: Cell<f32>,
    /// Cursor column and row, where the input method composes.
    pub cursor: (u16, u16),
    /// What the input method is composing, drawn at the cursor until it commits.
    pub preedit: String,
    pub place: Place,
    /// The cell under the pointer while Cmd is held, where a link is underlined.
    pub pointer: Option<(u16, u16)>,
    /// Rows of history the terminal keeps.
    pub scrollback: usize,
    /// Where the screen sits in the scrollback.
    pub viewport: Viewport,
    /// The find bar, while it is open.
    pub find: Option<FindBar>,
    /// What the search last found.
    pub found: Option<Found>,
    /// Copy mode's cursor, while it is on.
    pub copy: Option<CopyMode>,
    /// Quick select's matches, while it is on.
    pub quick: Option<Vec<Hit>>,
    /// The command blocks on screen.
    pub blocks: Vec<crate::blocks::Shown>,
    /// The block picked by a click on its gutter mark, which the block actions act on.
    pub block: Option<u64>,
    /// The block whose gutter mark is under the pointer.
    pub block_hover: Option<u64>,
    /// Wheel travel in points not yet turned into whole rows.
    wheel: f32,
    /// The git view, in a pane that shows it instead of a terminal.
    pub git: Option<Box<crate::gitview::View>>,
    /// What the pane is doing, for the tab list and notifications.
    tracker: Tracker,
}

impl Pane {
    pub fn new(
        id: PaneId,
        kind: PaneKind,
        argv: Vec<String>,
        start_in: Option<PathBuf>,
        (cols, rows): (u16, u16),
    ) -> Self {
        Pane {
            id,
            kind,
            argv,
            start_in,
            term: None,
            session: None,
            cols,
            rows: (0..rows).map(|_| Rc::new(empty_row())).collect(),
            shaped: Shaped::default(),
            plain: Vec::new(),
            lines: Vec::new(),
            selection: None,
            reporting: false,
            requested: Cell::new((cols, rows)),
            scale: Cell::new(vt::DEFAULT_SCALE),
            cursor: (0, 0),
            preedit: String::new(),
            place: Place::default(),
            pointer: None,
            scrollback: DEFAULT_SCROLLBACK,
            viewport: Viewport::default(),
            find: None,
            found: None,
            copy: None,
            quick: None,
            blocks: Vec::new(),
            block: None,
            block_hover: None,
            wheel: 0.0,
            git: None,
            tracker: Tracker::default(),
        }
    }

    /// Starts the shell at the size last requested.
    pub fn start(&mut self, wake: Waker) {
        if self.kind == PaneKind::Tool(Tool::GitView) && self.git.is_none() {
            let root = self.start_in.clone().unwrap_or_else(|| PathBuf::from("."));
            self.git = Some(Box::new(crate::gitview::View::start(root, wake)));
            return;
        }
        if matches!(self.kind, PaneKind::Tool(tool) if tool.native()) {
            return;
        }
        let (cols, rows) = self.requested.get();
        let started = match crate::mux::active() {
            Some(socket) => self.start_in_server(socket, wake),
            None => vt::spawn(&self.argv, self.start_in.as_deref(), cols, rows, self.scrollback, wake),
        };
        match started {
            Ok(term) => {
                self.session = term.session;
                self.term = Some(term);
            }
            Err(e) => eprintln!("lena: cannot start the shell: {e}"),
        }
    }

    /// Attaches to the pane's session in the server, or starts one there when it has none or
    /// the session is gone.
    fn start_in_server(&self, socket: &std::path::Path, wake: Waker) -> std::io::Result<Handle> {
        let (cols, rows) = self.requested.get();
        let size = crate::mux::proto::Size {
            cols,
            rows,
            scale: self.scale.get(),
        };
        if let Some(id) = self.session {
            match crate::mux::client::attach(socket, id, size, wake.clone()) {
                Ok(term) => return Ok(term),
                Err(e) => eprintln!("lena: session {id} is gone ({e}); starting a new shell"),
            }
        }
        crate::mux::client::spawn(
            socket,
            &self.argv,
            self.start_in.as_deref(),
            size,
            self.scrollback,
            wake,
        )
    }

    /// Takes the rows the terminal thread published; true when any changed.
    pub fn pump(&mut self) -> bool {
        let mut changed = self.git.as_mut().is_some_and(|g| g.pump());
        while let Some(batch) = self.term.as_ref().and_then(Handle::try_recv) {
            self.apply(batch);
            changed = true;
        }
        if changed {
            self.shaped.trim();
        }
        changed
    }

    /// Takes one batch. A selection moves with its lines when output or the wheel moves the
    /// screen through the scrollback, and is dropped when the text under it changes.
    fn apply(&mut self, batch: vt::Batch) {
        self.cols = batch.cols;
        if let Some(cursor) = batch.cursor {
            self.cursor = cursor;
        }
        let rows = usize::from(batch.rows);
        let moved = batch.viewport.offset as i64 - self.viewport.offset as i64;
        if moved != 0 && self.viewport.len > 0 {
            if let Some(sel) = &mut self.selection
                && !sel.shift(moved, batch.rows)
            {
                self.selection = None;
            }
            let n = (moved.unsigned_abs() as usize).min(self.lines.len());
            if moved > 0 {
                self.lines.drain(..n);
            } else {
                self.lines.splice(..0, std::iter::repeat_n(Vec::new(), n));
                self.lines.truncate(rows);
            }
        }
        self.viewport = batch.viewport;
        self.found = batch.found;
        self.blocks = batch.blocks;
        self.tracker.queue(batch.signals);
        self.rows.resize_with(rows, || Rc::new(empty_row()));
        self.plain.resize_with(rows, PlainRow::default);
        self.lines.resize_with(rows, Vec::new);
        for row in batch.changed {
            let y = usize::from(row.y);
            if y >= rows {
                continue;
            }
            let line = chars(&row);
            if self.lines[y].iter().any(|c| !c.is_whitespace())
                && line != self.lines[y]
                && let Some(sel) = self.selection
                && sel.columns(&self.lines, row.y, self.cols).is_some()
            {
                self.selection = None;
            }
            self.rows[y] = self.shaped.row(&row);
            self.lines[y] = line;
            self.plain[y] = row;
        }
    }

    /// Builds the rows again in the current font, and asks the terminal for every row in the
    /// current palette: after the theme, the font, its size or ligatures change.
    pub fn restyle(&mut self) {
        self.shaped = Shaped::default();
        self.rows = self.plain.iter().map(|p| self.shaped.row(p)).collect();
        if let Some(term) = &self.term {
            term.repaint();
        }
    }

    /// The selected text, with every grapheme cluster the terminal kept in one cell (a joined
    /// emoji, a letter with combining marks) copied whole.
    pub fn selected_text(&self) -> Option<String> {
        let sel = self.selection?;
        Some(sel.text_with(&self.lines, |x, y| {
            let row = self.plain.get(usize::from(y))?;
            row.pinned.iter().find(|p| p.0 == x).map(|p| p.2.as_str())
        }))
    }

    /// The link under the pointer while Cmd is held, and its row.
    pub fn hovered(&self) -> Option<(u16, Link)> {
        let (x, y) = self.pointer?;
        let row = self.plain.get(usize::from(y))?;
        let line = self.lines.get(usize::from(y))?;
        links::at(row, line, x).map(|link| (y, link))
    }

    /// The rows to draw, with the selection, the search matches, quick select's matches and the
    /// copy-mode cursor highlighted and the hovered link underlined. Only rows with a highlight
    /// are built again; the rest are the cached rows.
    pub fn visible_rows(&self) -> Vec<Rc<GridRow>> {
        let hovered = self.hovered();
        let marks = self.found.as_ref().map_or(&[][..], |f| &f.marks[..]);
        let hits = self.quick.as_deref().unwrap_or(&[]);
        if self.selection.is_none() && hovered.is_none() && marks.is_empty() && hits.is_empty() && self.copy.is_none() {
            return self.rows.clone();
        }
        let mut lit: Vec<(u16, u16, Rgb)> = Vec::new();
        (0..self.rows.len())
            .map(|y| {
                lit.clear();
                lit.extend(marks.iter().filter(|m| usize::from(m.y) == y).map(find::fill));
                lit.extend(
                    hits.iter()
                        .filter(|h| usize::from(h.y) == y)
                        .map(|h| (h.start, h.end, p().found)),
                );
                if let Some(cols) = self.selection.and_then(|s| s.columns(&self.lines, y as u16, self.cols)) {
                    lit.push((cols.0, cols.1, p().selection));
                }
                if let Some(CopyMode { cursor: (x, cy) }) = self.copy
                    && usize::from(cy) == y
                {
                    lit.push((x, x + 1, p().accent));
                }
                let link = hovered
                    .as_ref()
                    .filter(|(ly, _)| usize::from(*ly) == y)
                    .map(|(_, l)| (l.start, l.end));
                if lit.is_empty() && link.is_none() {
                    return self.rows[y].clone();
                }
                let plain = self.plain.get(y).cloned().unwrap_or_default();
                Rc::new(grid_row(&plain, &lit, link))
            })
            .collect()
    }

    /// Scrolls through history for a wheel or trackpad move of `dy` points (positive pulls the
    /// content down, toward older rows) at `x`, `y` in the grid's points. On a screen that does
    /// not scroll through history the travel goes to the app as wheel reports or arrow keys.
    /// False before the shell starts, so the event goes on.
    pub fn wheel(&mut self, dy: f32, x: f32, y: f32) -> bool {
        let Some(term) = &self.term else { return false };
        self.wheel += dy;
        let rows = (self.wheel / cell_h()).trunc();
        if rows != 0.0 {
            self.wheel -= rows * cell_h();
            if term.scrollable() {
                term.scroll(Scroll::Lines(-(rows as isize)));
            } else {
                term.wheel(WheelInput {
                    lines: -(rows as i32),
                    x,
                    y,
                });
            }
        }
        true
    }

    /// Scrolls through history by `pages` screens; false when the screen does not scroll.
    pub fn page(&mut self, pages: isize) -> bool {
        match self.term.as_ref().filter(|t| t.scrollable()) {
            Some(term) => {
                term.scroll(Scroll::Pages(pages));
                true
            }
            None => false,
        }
    }

    /// Asks the terminal for a new grid size or display scale when either differs from the
    /// last one asked; the scale changes when the window moves to a display of another one.
    /// Before the shell starts it only records the size to start at.
    pub fn fit(&self, size: (u16, u16), scale: f32) {
        let Some(term) = &self.term else {
            self.requested.set(size);
            return;
        };
        if size != self.requested.get() || scale != self.scale.get() {
            term.resize(size.0, size.1, scale);
            self.requested.set(size);
            self.scale.set(scale);
        }
    }

    /// What the pane is doing: a running command, an agent and its task, a bell waiting for you.
    pub fn activity(&self) -> &Activity {
        self.tracker.activity()
    }

    /// Sets [`Self::activity`] outright, for scenes with fixed readings.
    pub fn set_activity(&mut self, activity: Activity) {
        self.tracker.set_activity(activity);
    }

    /// Brings [`Self::activity`] up to date with the output and the probe's latest place;
    /// `active` is whether the pane is the one with focus on screen, which clears what it
    /// flagged. Returns the notifications the pane asks for.
    pub fn track(&mut self, active: bool, now: std::time::Instant) -> Vec<Notice> {
        self.tracker.update(&self.place, active, now)
    }

    /// The last `n` rows of the screen with text on them, oldest first and without trailing
    /// blanks, for a live preview.
    pub fn preview_lines(&self, n: usize) -> Vec<String> {
        let mut out: Vec<String> = self
            .lines
            .iter()
            .rev()
            .map(|l| {
                let s: String = l.iter().filter(|c| **c != selection::SPACER).collect();
                s.trim_end().to_string()
            })
            .filter(|l| !l.is_empty())
            .take(n)
            .collect();
        out.reverse();
        out
    }

    pub fn exited(&self) -> bool {
        self.term
            .as_ref()
            .is_some_and(|t| t.exited.load(std::sync::atomic::Ordering::Acquire))
    }

    pub fn pid(&self) -> Option<u32> {
        self.term.as_ref().and_then(|t| t.pid)
    }

    /// Where a tool panel opened from this pane starts: the top of its git work tree for the
    /// tools that work on one, else its folder.
    pub fn dir_for(&self, kind: PaneKind) -> Option<PathBuf> {
        match (kind, &self.place.git) {
            (PaneKind::Tool(tool), Some(git)) if tool.in_repo() => Some(git.root.clone()),
            _ => self.cwd().map(std::path::Path::to_path_buf),
        }
    }

    /// The folder the pane is in: where the probe last saw it, else where it started.
    pub fn cwd(&self) -> Option<&std::path::Path> {
        self.place.cwd.as_deref().or(self.start_in.as_deref())
    }

    /// The pane's label: on SSH the remote command (its group already names the host), else
    /// `ssh` and the host; the tool's name in a tool panel; the foreground program with its
    /// first meaningful argument (`nvim tab.rs`, `bun run dev`); else the folder's name.
    pub fn title(&self) -> String {
        let place = &self.place;
        let short = place.command.as_deref().and_then(crate::probe::short_command);
        if let Some(host) = &place.ssh {
            return short.unwrap_or_else(|| format!("ssh {host}"));
        }
        if let PaneKind::Tool(tool) = self.kind {
            return tool.name().into();
        }
        if let Some(title) = short.or_else(|| place.program.clone()) {
            return title;
        }
        match self.cwd() {
            Some(cwd) if Some(cwd) == home().as_deref() => "~".into(),
            Some(cwd) => cwd.file_name().map_or("/".into(), |n| n.to_string_lossy().into_owned()),
            None => "shell".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotate_moves_each_pane_one_place_and_skips_the_hidden_drawer() {
        let mut l = Layout::default();
        assert!(!l.rotate(), "one pane has nowhere to go");
        l.split(Split::Right);
        l.split(Split::Down);
        assert_eq!(l.ids(), vec![0, 1, 2]);
        let focus = l.focus;
        assert!(l.rotate());
        assert_eq!(l.ids(), vec![2, 0, 1]);
        assert_eq!(l.focus, focus, "focus follows its pane");
        l.hidden = Some(1);
        l.rotate();
        assert_eq!(l.ids(), vec![0, 2, 1]);
    }

    const AREA: Rect = [0.0, 0.0, 801.0, 401.0];

    fn rect(l: &Layout, id: PaneId) -> Rect {
        l.layout(AREA).0.into_iter().find(|(i, _)| *i == id).unwrap().1
    }

    fn batch(offset: u64, lines: &[&str]) -> vt::Batch {
        vt::Batch {
            cols: 10,
            rows: lines.len() as u16,
            changed: lines
                .iter()
                .enumerate()
                .map(|(y, t)| PlainRow {
                    y: y as u16,
                    text: format!("{t:<10}"),
                    ..PlainRow::default()
                })
                .collect(),
            cursor: None,
            viewport: Viewport {
                offset,
                total: offset + lines.len() as u64,
                len: lines.len() as u64,
            },
            found: None,
            signals: Vec::new(),
            blocks: Vec::new(),
        }
    }

    #[test]
    fn a_selection_follows_its_lines_as_output_scrolls() {
        let mut pane = Pane::new(0, PaneKind::Shell, Vec::new(), None, (10, 3));
        pane.apply(batch(0, &["one", "two", "three"]));
        pane.selection = Some(Selection {
            anchor: (0, 1),
            head: (2, 1),
            unit: selection::Unit::Cell,
        });
        pane.apply(batch(1, &["two", "three", "four"]));
        let sel = pane.selection.expect("kept while its line is on screen");
        assert_eq!((sel.anchor, sel.head), ((0, 0), (2, 0)));
        assert_eq!(sel.text(&pane.lines), "two");
        pane.apply(batch(2, &["three", "four", "five"]));
        assert_eq!(pane.selection, None, "dropped once its line scrolled away");
    }

    #[test]
    fn copying_a_joined_emoji_copies_the_whole_cluster() {
        let family = "👩\u{200d}💻";
        let mut pane = Pane::new(0, PaneKind::Shell, Vec::new(), None, (10, 1));
        let mut b = batch(0, &["a   b"]);
        b.changed[0].pinned = vec![(1, 2, family.to_string(), p().fg)];
        pane.apply(b);
        pane.selection = Some(Selection {
            anchor: (0, 0),
            head: (4, 0),
            unit: selection::Unit::Cell,
        });
        assert_eq!(pane.selected_text().as_deref(), Some(format!("a{family} b").as_str()));
    }

    #[test]
    fn a_selection_is_dropped_when_its_text_changes() {
        let mut pane = Pane::new(0, PaneKind::Shell, Vec::new(), None, (10, 2));
        pane.apply(batch(0, &["one", "two"]));
        pane.selection = Some(Selection {
            anchor: (0, 0),
            head: (2, 0),
            unit: selection::Unit::Cell,
        });
        pane.apply(batch(0, &["uno", "two"]));
        assert_eq!(pane.selection, None);
    }

    #[test]
    fn splitting_halves_the_focused_pane_and_focuses_the_new_one() {
        let mut l = Layout::default();
        assert_eq!(l.split(Split::Right), 1);
        assert_eq!((l.focus, l.ids()), (1, vec![0, 1]));
        assert_eq!(rect(&l, 0), [0.0, 0.0, 400.0, 401.0]);
        assert_eq!(rect(&l, 1), [401.0, 0.0, 400.0, 401.0]);
        let (_, dividers) = l.layout(AREA);
        assert_eq!(dividers.len(), 1);
        assert_eq!(dividers[0].rect, [400.0, 0.0, DIVIDER, 401.0]);

        assert_eq!(l.split(Split::Down), 2);
        assert_eq!(l.ids(), vec![0, 1, 2]);
        assert_eq!(rect(&l, 1), [401.0, 0.0, 400.0, 200.0]);
        assert_eq!(rect(&l, 2), [401.0, 201.0, 400.0, 200.0]);
    }

    #[test]
    fn closing_gives_the_room_to_the_sibling() {
        let mut l = Layout::default();
        l.split(Split::Right);
        l.split(Split::Down);
        assert!(l.close(2));
        assert_eq!((l.focus, l.ids()), (1, vec![0, 1]));
        assert_eq!(rect(&l, 1), [401.0, 0.0, 400.0, 401.0]);
        l.focus = 0;
        assert!(l.close(1));
        assert_eq!((l.focus, l.ids()), (0, vec![0]));
        assert!(!l.close(0), "the last pane stays");
        assert_eq!(rect(&l, 0), AREA);
    }

    #[test]
    fn closing_the_first_side_focuses_the_second() {
        let mut l = Layout::default();
        l.split(Split::Right);
        l.split(Split::Down);
        l.focus = 0;
        assert!(l.close(0));
        assert_eq!(l.focus, 1);
        assert_eq!(rect(&l, 2), [0.0, 201.0, 801.0, 200.0]);
    }

    #[test]
    fn focus_moves_to_the_neighbor_in_each_direction() {
        // 0 | 1
        //   | -
        //   | 2
        let mut l = Layout::default();
        l.split(Split::Right);
        l.split(Split::Down);
        assert!(l.move_focus(Dir::Up));
        assert_eq!(l.focus, 1);
        assert!(!l.move_focus(Dir::Up));
        assert!(!l.move_focus(Dir::Right));
        assert!(l.move_focus(Dir::Left));
        assert_eq!(l.focus, 0);
        assert!(l.move_focus(Dir::Right));
        assert_eq!(l.focus, 1, "of two neighbors at the same distance, the first");
        assert!(l.move_focus(Dir::Down));
        assert_eq!(l.focus, 2);
    }

    #[test]
    fn resizing_moves_the_nearest_divider_across_the_direction() {
        let mut l = Layout::default();
        l.split(Split::Right);
        l.split(Split::Down);
        assert!(l.resize(Dir::Left, STEP));
        assert_eq!(rect(&l, 0)[2], 360.0);
        assert!(l.resize(Dir::Down, STEP));
        assert_eq!(rect(&l, 1)[3], 220.0);
        for _ in 0..20 {
            l.resize(Dir::Right, STEP);
        }
        assert_eq!(l.ratio(&[]), Some(1.0 - MIN_RATIO));
        l.focus = 0;
        assert!(!l.resize(Dir::Up, STEP), "no top/bottom split around the left pane");
        l.set_ratio(&[], 0.25);
        assert_eq!(rect(&l, 0)[2], 200.0);
    }

    #[test]
    fn a_zoomed_pane_fills_the_area_until_focus_moves() {
        let mut l = Layout::default();
        assert!(!l.toggle_zoom(), "nothing to zoom with one pane");
        l.split(Split::Right);
        assert!(l.toggle_zoom());
        let (panes, dividers) = l.layout(AREA);
        assert_eq!((panes, dividers.len()), (vec![(1, AREA)], 0));
        l.move_focus(Dir::Left);
        assert!(!l.zoomed);
        assert_eq!(l.layout(AREA).0.len(), 2);
    }

    #[test]
    fn a_hidden_pane_gives_its_room_to_its_sibling() {
        let mut l = Layout::default();
        l.split(Split::Right);
        let drawer = l.split_root(Split::Down, 0.3);
        assert_eq!((drawer, l.focus, l.ids()), (2, 2, vec![0, 1, 2]));
        assert_eq!(rect(&l, 2), [0.0, 281.0, 801.0, 120.0]);
        l.hidden = Some(drawer);
        l.focus = 1;
        let (panes, dividers) = l.layout(AREA);
        assert_eq!(panes.len(), 2);
        assert_eq!(rect(&l, 1), [401.0, 0.0, 400.0, 401.0]);
        assert_eq!(dividers.len(), 1);
        assert_eq!(dividers[0].path, vec![false], "the drawn divider moves the real split");
        assert!(!l.move_focus(Dir::Down), "focus does not go to the hidden pane");
        l.hidden = None;
        assert!(l.move_focus(Dir::Down));
        assert_eq!(l.focus, 2);
    }

    #[test]
    fn closing_the_last_visible_pane_shows_the_hidden_one() {
        let mut l = Layout::default();
        let drawer = l.split_root(Split::Down, 0.3);
        l.hidden = Some(drawer);
        l.focus = 0;
        assert!(l.close(0));
        assert_eq!((l.focus, l.hidden), (drawer, None));
    }

    #[test]
    fn a_missing_tool_says_how_to_install_it() {
        for (tool, install) in [
            (Tool::Git, "brew install lazygit"),
            (Tool::Diff, "brew install hunk"),
            (Tool::PullRequests, "brew install gh"),
            (Tool::Btop, "brew install btop"),
            (Tool::Lazydocker, "brew install lazydocker"),
        ] {
            let script = tool.script();
            assert!(script.contains(install), "{script}");
        }
        assert!(Tool::Diff.script().contains("exec hunk diff"));
        assert!(Tool::PullRequests.script().contains("exec gh dash"));
        assert!(Tool::Git.in_repo() && !Tool::Docker.in_repo());
    }

    #[test]
    fn the_docker_panel_says_how_to_install_lazydocker_instead_of_printing_docker_ps() {
        let out = std::process::Command::new("/bin/sh")
            .args(["-c", &Tool::Lazydocker.script()])
            .env("PATH", "/usr/bin:/bin")
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&out.stdout);
        assert!(out.contains("lazydocker is not installed"), "{out}");
        assert!(out.contains("brew install lazydocker"), "{out}");
        assert!(!Tool::Lazydocker.script().contains("docker ps"));
    }

    #[test]
    fn a_pane_fits_the_grid_inside_its_padding() {
        assert_eq!(
            cells([
                0.0,
                0.0,
                2.0 * PAD_X + 80.0,
                2.0 * PAD_Y + crate::theme::caption_h() + 32.0
            ]),
            (10, 2)
        );
        assert_eq!(cells([0.0, 0.0, 0.0, 0.0]), (2, 1));
    }
}
