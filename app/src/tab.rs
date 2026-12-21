//! A tab: a tree of split panes, each a terminal of its own (see `panes`), and the row
//! building they share.

use std::cell::Cell;
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use rune::Waker;

use crate::panes::{self, Layout, Pane, PaneId, PaneKind, Rect, Split, Tool};

pub use crate::panes::rows::{LIGATURES, Shaped, style};
pub use crate::paths::{home, tilde};

/// A tab's identity, unique while the app runs. Whatever outlives the moment it was made (an open
/// menu, a drag, an answer from another thread) keeps this rather than the tab's position, which
/// changes as tabs close and move.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TabId(u64);

impl TabId {
    pub fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        TabId(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// A pane of a tab, wherever the tab is now; pane ids alone are unique only in their tab.
pub type PaneAt = (TabId, PaneId);

/// A tab: its panes and how they are laid out. It reads as its focused pane, so code that works
/// on "the terminal" of a tab works on the one with focus.
pub struct Tab {
    pub id: TabId,
    pub panes: Vec<Pane>,
    pub layout: Layout,
    /// The room the panes were last laid out in, which a new pane is sized from.
    area: Cell<Rect>,
    /// The drawer pane along the bottom, once opened, and the pane focused before it.
    drawer: Option<(PaneId, PaneId)>,
    /// The group the tab is in; see `groups`.
    pub group: crate::groups::Member,
}

impl Tab {
    pub fn new(argv: Vec<String>, start_in: Option<PathBuf>, size: (u16, u16)) -> Self {
        Tab {
            id: TabId::next(),
            panes: vec![Pane::new(0, PaneKind::Shell, argv, start_in, size)],
            layout: Layout::default(),
            area: Cell::new([0.0; 4]),
            drawer: None,
            group: Default::default(),
        }
    }

    /// A tab put back together from a saved layout; its panes start with [`Self::start`].
    pub fn restored(panes: Vec<Pane>, layout: Layout, drawer: Option<(PaneId, PaneId)>) -> Self {
        Tab {
            id: TabId::next(),
            panes,
            layout,
            area: Cell::new([0.0; 4]),
            drawer,
            group: Default::default(),
        }
    }

    /// The drawer pane and the pane focused before it, once the drawer opened.
    pub fn drawer(&self) -> Option<(PaneId, PaneId)> {
        self.drawer
    }

    pub fn focused(&self) -> &Pane {
        self.pane(self.layout.focus).unwrap_or(&self.panes[0])
    }

    pub fn focused_mut(&mut self) -> &mut Pane {
        let focus = self.layout.focus;
        let i = self.panes.iter().position(|p| p.id == focus).unwrap_or(0);
        &mut self.panes[i]
    }

    pub fn pane(&self, id: PaneId) -> Option<&Pane> {
        self.panes.iter().find(|p| p.id == id)
    }

    pub fn pane_mut(&mut self, id: PaneId) -> Option<&mut Pane> {
        self.panes.iter_mut().find(|p| p.id == id)
    }

    /// How many panes the tab holds, the drawer included.
    #[cfg(test)]
    pub fn panes(&self) -> usize {
        self.panes.len()
    }

    /// How many panes the sidebar counts as the tab's split: all but the drawer.
    pub fn splits(&self) -> usize {
        let drawer = self.drawer.map(|(id, _)| id).filter(|id| self.pane(*id).is_some());
        self.panes.len() - usize::from(drawer.is_some())
    }

    /// Starts every pane's shell that has not started, at the size last requested.
    pub fn start(&mut self, wake: Waker) {
        for pane in self.panes.iter_mut().filter(|p| p.term.is_none()) {
            pane.start(wake.clone());
        }
    }

    /// Takes the rows every pane's terminal published; true when any changed.
    pub fn pump(&mut self) -> bool {
        self.panes.iter_mut().fold(false, |changed, p| p.pump() | changed)
    }

    /// The shells' process ids, for the probe.
    pub fn pids(&self) -> impl Iterator<Item = u32> + '_ {
        self.panes.iter().filter_map(Pane::pid)
    }

    /// Lays the panes out in `area` and asks each terminal for the grid that fits its pane.
    pub fn fit(&self, area: Rect, scale: f32) {
        self.area.set(area);
        for (id, rect) in self.layout.layout(area).0 {
            if let Some(pane) = self.pane(id) {
                pane.fit(panes::cells(rect), scale);
            }
        }
    }

    /// Splits the focused pane, opening a shell in its folder, and focuses the new pane. The
    /// shell starts when `wake` is given; otherwise it waits for [`Self::start`].
    pub fn split(&mut self, split: Split, wake: Option<&Waker>) -> PaneId {
        self.add(PaneKind::Shell, Vec::new(), split, wake)
    }

    /// Splits the focused pane, running `argv` in place of a shell, and focuses the new pane.
    pub fn split_running(&mut self, argv: Vec<String>, split: Split, wake: Option<&Waker>) -> PaneId {
        self.add(PaneKind::Shell, argv, split, wake)
    }

    /// Splits the focused pane, opening a shell in `dir`, and focuses the new pane.
    pub fn split_in(&mut self, dir: PathBuf, split: Split, wake: Option<&Waker>) -> PaneId {
        let id = self.add(PaneKind::Shell, Vec::new(), split, None);
        if let Some(pane) = self.pane_mut(id) {
            pane.start_in = Some(dir);
            if let Some(wake) = wake {
                pane.start(wake.clone());
            }
        }
        id
    }

    /// Opens `tool` in a pane split off the focused one, at the top of the focused pane's
    /// repository for the git tools. A tab keeps one panel per tool: when it already shows
    /// `tool` for the same folder (or the panel has focus), the panel closes; when the focused
    /// pane is now in another repository, the panel opens again there in place of the old one.
    pub fn open_tool(&mut self, tool: Tool, split: Split, wake: Option<&Waker>) {
        let kind = PaneKind::Tool(tool);
        let Some((id, dir)) = self
            .panes
            .iter()
            .find(|p| p.kind == kind)
            .map(|p| (p.id, p.start_in.clone()))
        else {
            self.add(kind, tool.argv(), split, wake);
            return;
        };
        let focused = self.layout.focus == id;
        let here = self.focused().dir_for(kind);
        if !self.close_pane(id) {
            return;
        }
        if !focused && here.is_some() && here != dir {
            self.add(kind, tool.argv(), split, wake);
        }
    }

    /// Toggles the drawer, a short shell along the bottom of the tab: opens it the first time,
    /// hides it when it has focus (its shell keeps running), and otherwise shows and focuses it.
    pub fn toggle_drawer(&mut self, wake: Option<&Waker>) {
        let focus = self.layout.focus;
        match self.drawer.filter(|(id, _)| self.pane(*id).is_some()) {
            None => {
                let id = self.add_with(PaneKind::Shell, Vec::new(), wake, |l| l.split_root(Split::Down, DRAWER));
                self.drawer = Some((id, focus));
            }
            Some((id, back)) if focus == id && self.layout.hidden.is_none() => {
                self.layout.hidden = Some(id);
                self.layout.zoomed = false;
                self.layout.focus = if back != id && self.pane(back).is_some() {
                    back
                } else {
                    self.layout.first_visible()
                };
            }
            Some((id, _)) => {
                self.layout.hidden = None;
                self.layout.zoomed = false;
                self.layout.focus = id;
                self.drawer = Some((id, focus));
            }
        }
        if self.area.get()[2] > 0.0 {
            self.fit(self.area.get(), self.focused().scale.get());
        }
    }

    fn add(&mut self, kind: PaneKind, argv: Vec<String>, split: Split, wake: Option<&Waker>) -> PaneId {
        self.add_with(kind, argv, wake, |l| l.split(split))
    }

    /// Adds a pane where `place` puts it in the layout, sized as the focused one until the next
    /// fit, and starts it when `wake` is given.
    fn add_with(
        &mut self,
        kind: PaneKind,
        argv: Vec<String>,
        wake: Option<&Waker>,
        place: impl FnOnce(&mut Layout) -> PaneId,
    ) -> PaneId {
        let here = self.focused();
        let (cwd, size, scrollback) = (here.dir_for(kind), here.requested.get(), here.scrollback);
        let scale = here.scale.get();
        let id = place(&mut self.layout);
        let mut pane = Pane::new(id, kind, argv, cwd, size);
        pane.scrollback = scrollback;
        self.panes.push(pane);
        if self.area.get()[2] > 0.0 {
            self.fit(self.area.get(), scale);
        }
        if let (Some(wake), Some(pane)) = (wake, self.pane_mut(id)) {
            pane.start(wake.clone());
        }
        id
    }

    /// Closes pane `id`, ending its shell; false when it is the last one, which stays.
    pub fn close_pane(&mut self, id: PaneId) -> bool {
        if !self.layout.close(id) {
            return false;
        }
        self.panes.retain(|p| p.id != id);
        true
    }

    /// Closes the panes whose shell exited; false when that leaves the tab with none.
    pub fn reap(&mut self) -> bool {
        let exited: Vec<PaneId> = self.panes.iter().filter(|p| p.exited()).map(|p| p.id).collect();
        exited.into_iter().all(|id| self.close_pane(id))
    }

    /// The tab's label: the focused pane's.
    pub fn title(&self) -> String {
        self.focused().title()
    }
}

impl Deref for Tab {
    type Target = Pane;

    fn deref(&self) -> &Pane {
        self.focused()
    }
}

impl DerefMut for Tab {
    fn deref_mut(&mut self) -> &mut Pane {
        self.focused_mut()
    }
}

/// The drawer's share of the tab's height.
const DRAWER: f32 = 0.3;

#[cfg(test)]
mod tests;
