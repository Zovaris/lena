//! A tab: a tree of split panes, each a terminal of its own (see `panes`), and the row
//! building they share.

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::text::Span;
use rune::{GridRow, TextStyle, Waker};

use crate::panes::{self, Layout, Pane, PaneId, PaneKind, Rect, Split, Tool};
use crate::selection;
use crate::theme::{Rgb, cell_h, color, font, glyph_size};
use crate::vt::PlainRow;

/// A tab: its panes and how they are laid out. It reads as its focused pane, so code that works
/// on "the terminal" of a tab works on the one with focus.
pub struct Tab {
    pub panes: Vec<Pane>,
    pub layout: Layout,
    /// The room the panes were last laid out in, which a new pane is sized from.
    area: Cell<Rect>,
}

impl Tab {
    pub fn new(argv: Vec<String>, start_in: Option<PathBuf>, size: (u16, u16)) -> Self {
        Tab {
            panes: vec![Pane::new(0, PaneKind::Shell, argv, start_in, size)],
            layout: Layout::default(),
            area: Cell::new([0.0; 4]),
        }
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

    /// How many panes the tab is split into, for the sidebar.
    pub fn panes(&self) -> usize {
        self.panes.len()
    }

    /// The focused pane's folder, for the chrome.
    #[allow(dead_code, reason = "for the chrome")]
    pub fn cwd(&self) -> Option<&Path> {
        self.focused().cwd()
    }

    /// The focused pane's foreground program, for the chrome.
    #[allow(dead_code, reason = "for the chrome")]
    pub fn program(&self) -> Option<&str> {
        self.focused().place.program.as_deref()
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

    /// Opens `tool` in a pane split off the focused one, or closes it when the tab already
    /// shows it.
    pub fn open_tool(&mut self, tool: Tool, split: Split, wake: Option<&Waker>) {
        match self.panes.iter().find(|p| p.kind == PaneKind::Tool(tool)) {
            Some(pane) => {
                let id = pane.id;
                self.close_pane(id);
            }
            None => {
                self.add(PaneKind::Tool(tool), tool.argv(), split, wake);
            }
        }
    }

    fn add(&mut self, kind: PaneKind, argv: Vec<String>, split: Split, wake: Option<&Waker>) -> PaneId {
        let here = self.focused();
        let (cwd, size, scrollback) = (here.cwd().map(Path::to_path_buf), here.requested.get(), here.scrollback);
        let scale = here.scale.get();
        let id = self.layout.split(split);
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

pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// `path` with the home folder written as `~`.
pub fn tilde(path: &Path) -> String {
    match home().and_then(|h| path.strip_prefix(h).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// Whether the grid joins character sequences such as `->` and `!=` into ligatures; the
/// `ligatures` setting; panes restyle their rows when it changes.
pub static LIGATURES: AtomicBool = AtomicBool::new(true);

/// The grid's text style. The families are named rather than Rune's mono slot, which always
/// turns ligatures off.
pub fn style() -> TextStyle {
    let features = if LIGATURES.load(Ordering::Relaxed) {
        "'calt' 1, 'liga' 1"
    } else {
        "'calt' 0, 'liga' 0, 'clig' 0"
    };
    TextStyle::new(glyph_size(), 400.0)
        .family(rune::Family::Named(font().families()))
        .lh(cell_h())
        .features(features)
}

pub fn empty_row() -> GridRow {
    GridRow::new(String::new(), Vec::new(), style())
}

/// Rows already built, by content without their line, while some screen still shows them.
/// Scrolling moves every row to another line; a row found here keeps the layout Rune shaped for
/// it, so only rows new to the screen are shaped again. Wide and multi-codepoint cells are
/// shaped one by one, so reshaping a screen of them costs far more than plain text.
#[derive(Default)]
pub struct Shaped(HashMap<PlainRow, Rc<GridRow>>);

impl Shaped {
    /// The row to draw for `p`, the one already built for the same content when there is one.
    pub fn row(&mut self, p: &PlainRow) -> Rc<GridRow> {
        let key = PlainRow { y: 0, ..p.clone() };
        self.0
            .entry(key)
            .or_insert_with(|| Rc::new(grid_row(p, &[], None)))
            .clone()
    }

    /// Forgets the rows nothing else holds any more.
    pub fn trim(&mut self) {
        self.0.retain(|_, row| Rc::strong_count(row) > 1);
    }
}

/// Each column's character: the first of a pinned cell's text in its column, and
/// [`selection::SPACER`] in the columns after it that a wide cell covers.
pub fn chars(p: &PlainRow) -> Vec<char> {
    let mut line: Vec<char> = p.text.chars().collect();
    for (x, width, text, _) in &p.pinned {
        let x = usize::from(*x);
        if let (Some(slot), Some(c)) = (line.get_mut(x), text.chars().next()) {
            *slot = c;
        }
        for slot in line.iter_mut().skip(x + 1).take(usize::from(*width).saturating_sub(1)) {
            *slot = selection::SPACER;
        }
    }
    line
}

/// The row to draw for `p`, with the column ranges in `lit` drawn over its own fills and the
/// columns in `underline` underlined.
pub fn grid_row(p: &PlainRow, lit: &[(u16, u16, Rgb)], underline: Option<(u16, u16)>) -> GridRow {
    // Text in the default color gets a span of its own too: a row draws unstyled text in
    // Rune's text color, not the theme's.
    let fg = crate::theme::p().fg;
    let plain = |a: usize, b: usize| {
        let mut s = Span::new(a, b);
        s.color = Some(color(fg));
        s
    };
    let mut spans: Vec<Span> = Vec::with_capacity(p.spans.len() * 2 + 1);
    let mut at = 0;
    for t in &p.spans {
        if t.start > at {
            spans.push(plain(at, t.start));
        }
        let mut s = Span::new(t.start, t.end);
        s.color = Some(color(t.fg));
        s.italic = t.italic;
        s.underline = t.underline.map(color);
        spans.push(if t.bold { s.bold() } else { s });
        at = at.max(t.end);
    }
    if p.text.len() > at {
        spans.push(plain(at, p.text.len()));
    }
    if let Some((a, b)) = underline {
        let byte = |col: u16| {
            p.text
                .char_indices()
                .nth(usize::from(col))
                .map_or(p.text.len(), |(i, _)| i)
        };
        let mut s = Span::new(byte(a), byte(b));
        s.underline = Some(color(fg));
        spans.push(s);
    }
    let mut row = GridRow::new(p.text.clone(), spans, style()).byte_order(true);
    for &(a, b, c) in &p.fills {
        row = row.fill(a, b, color(c));
    }
    for &(a, b, c) in lit {
        row = row.fill(a, b, color(c));
    }
    for (x, width, text, c) in &p.pinned {
        row = row.cell(*x, *width, text.clone(), style(), color(*c));
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::Place;

    fn tab(place: Place) -> Tab {
        let mut tab = Tab::new(Vec::new(), Some(PathBuf::from("/tmp/start")), (10, 2));
        tab.place = place;
        tab
    }

    #[test]
    fn previews_keep_the_last_rows_with_text() {
        let mut tab = tab(Place::default());
        tab.lines = ["$ cargo build", "", "  Compiling app   ", "", ""]
            .iter()
            .map(|l| l.chars().collect())
            .collect();
        tab.lines[3] = vec!['日', selection::SPACER, '本'];
        assert_eq!(tab.preview_lines(2), vec!["  Compiling app", "日本"]);
        assert_eq!(tab.preview_lines(9).len(), 3);
    }

    #[test]
    fn a_row_that_scrolls_keeps_its_built_row() {
        let mut shaped = Shaped::default();
        let row = |y, text: &str| PlainRow {
            y,
            text: text.into(),
            ..PlainRow::default()
        };
        let first = shaped.row(&row(5, "日本"));
        assert!(Rc::ptr_eq(&first, &shaped.row(&row(4, "日本"))));
        assert!(!Rc::ptr_eq(&first, &shaped.row(&row(4, "中文"))));
        drop(first);
        shaped.trim();
        assert!(shaped.0.is_empty(), "rows nothing holds are forgotten");
    }

    #[test]
    fn titles_prefer_ssh_then_the_program_then_the_folder() {
        assert_eq!(tab(Place::default()).title(), "start");
        let cwd = Some(PathBuf::from("/src/terminal"));
        assert_eq!(
            tab(Place {
                cwd: cwd.clone(),
                ..Place::default()
            })
            .title(),
            "terminal"
        );
        let program = Some("nvim".to_string());
        assert_eq!(
            tab(Place {
                cwd: cwd.clone(),
                program: program.clone(),
                ..Place::default()
            })
            .title(),
            "nvim"
        );
        let ssh = Some("web-1".to_string());
        assert_eq!(
            tab(Place {
                cwd,
                program,
                ssh,
                ..Place::default()
            })
            .title(),
            "ssh web-1"
        );
    }
}
