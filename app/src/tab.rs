//! A tab: one shell on its own PTY and terminal thread, the screen rows it last published, its
//! selection and input-method composition, and where the probe last saw it.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::text::Span;
use rune::{GridRow, TextStyle, Waker};

use crate::activity::{Activity, Notice, Tracker};
use crate::find::{self, FindBar};
use crate::links::{self, Link};
use crate::probe::Place;
use crate::selection::{self, HIGHLIGHT, Selection};
use crate::settings::DEFAULT_SCROLLBACK;
use crate::theme::{CELL_H, FG, FONT_SIZE, MONO_FAMILIES, Rgb, color};
use crate::vt::{self, Found, Handle, PlainRow, Scroll, Viewport};

pub struct Tab {
    /// Command to run; the login shell when empty.
    pub argv: Vec<String>,
    /// Folder the shell starts in; the app's own when `None`.
    pub start_in: Option<PathBuf>,
    pub term: Option<Handle>,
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
    /// Wheel travel in points not yet turned into whole rows.
    wheel: f32,
    /// What the tab is doing, for the tab bar and notifications.
    tracker: Tracker,
}

impl Tab {
    pub fn new(argv: Vec<String>, start_in: Option<PathBuf>, (cols, rows): (u16, u16)) -> Self {
        Tab {
            argv,
            start_in,
            term: None,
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
            wheel: 0.0,
            tracker: Tracker::default(),
        }
    }

    /// Starts the shell at the size last requested.
    pub fn start(&mut self, wake: Waker) {
        let (cols, rows) = self.requested.get();
        match vt::spawn(&self.argv, self.start_in.as_deref(), cols, rows, self.scrollback, wake) {
            Ok(term) => self.term = Some(term),
            Err(e) => eprintln!("terminal: cannot start the shell: {e}"),
        }
    }

    /// Takes the rows the terminal thread published; true when any changed. A selection over a
    /// row whose text changed is dropped.
    pub fn pump(&mut self) -> bool {
        let Some(term) = &self.term else { return false };
        let mut changed = false;
        while let Some(batch) = term.try_recv() {
            self.cols = batch.cols;
            if let Some(cursor) = batch.cursor {
                self.cursor = cursor;
            }
            if batch.viewport.offset != self.viewport.offset && !batch.viewport.at_bottom() {
                self.selection = None;
            }
            self.viewport = batch.viewport;
            self.found = batch.found;
            self.tracker.queue(batch.signals);
            let rows = usize::from(batch.rows);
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
            changed = true;
        }
        if changed {
            self.shaped.trim();
        }
        changed
    }

    /// The link under the pointer while Cmd is held, and its row.
    pub fn hovered(&self) -> Option<(u16, Link)> {
        let (x, y) = self.pointer?;
        let row = self.plain.get(usize::from(y))?;
        let line = self.lines.get(usize::from(y))?;
        links::at(row, line, x).map(|link| (y, link))
    }

    /// The rows to draw, with the selection and the search matches highlighted and the hovered
    /// link underlined. Only rows with a highlight are built again; the rest are the cached rows.
    pub fn visible_rows(&self) -> Vec<Rc<GridRow>> {
        let hovered = self.hovered();
        let marks = self.found.as_ref().map_or(&[][..], |f| &f.marks[..]);
        if self.selection.is_none() && hovered.is_none() && marks.is_empty() {
            return self.rows.clone();
        }
        let mut lit: Vec<(u16, u16, Rgb)> = Vec::new();
        (0..self.rows.len())
            .map(|y| {
                lit.clear();
                lit.extend(marks.iter().filter(|m| usize::from(m.y) == y).map(find::fill));
                if let Some(cols) = self.selection.and_then(|s| s.columns(&self.lines, y as u16, self.cols)) {
                    lit.push((cols.0, cols.1, HIGHLIGHT));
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
    /// content down, toward older rows); false when the screen does not scroll, so the event
    /// goes on.
    pub fn wheel(&mut self, dy: f32) -> bool {
        let Some(term) = self.term.as_ref().filter(|t| t.scrollable()) else {
            return false;
        };
        self.wheel += dy;
        let rows = (self.wheel / CELL_H).trunc();
        if rows != 0.0 {
            self.wheel -= rows * CELL_H;
            term.scroll(Scroll::Lines(-(rows as isize)));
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
    pub fn fit(&self, size: (u16, u16), scale: f32) {
        if (size != self.requested.get() || scale != self.scale.get())
            && let Some(term) = &self.term
        {
            term.resize(size.0, size.1, scale);
            self.requested.set(size);
            self.scale.set(scale);
        }
    }

    /// What the tab is doing: a running command, an agent and its task, a bell waiting for you.
    pub fn activity(&self) -> &Activity {
        self.tracker.activity()
    }

    /// Sets [`Self::activity`] outright, for scenes with fixed readings.
    pub fn set_activity(&mut self, activity: Activity) {
        self.tracker.set_activity(activity);
    }

    /// How many panes the tab is split into.
    pub fn panes(&self) -> usize {
        1
    }

    /// Brings [`Self::activity`] up to date with the output and the probe's latest place;
    /// `active` is whether the tab is the one on screen, which clears what it flagged. Returns
    /// the notifications the tab asks for.
    pub fn track(&mut self, active: bool, now: std::time::Instant) -> Vec<Notice> {
        self.tracker.update(&self.place, active, now)
    }

    /// The last `n` rows of the screen with text on them, oldest first and without trailing
    /// blanks, for a live preview of the tab.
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

    /// The tab's label: the SSH host, else the foreground program, else the folder's name.
    pub fn title(&self) -> String {
        let place = &self.place;
        if let Some(host) = &place.ssh {
            return format!("ssh {host}");
        }
        if let Some(program) = &place.program {
            return program.clone();
        }
        match place.cwd.as_deref().or(self.start_in.as_deref()) {
            Some(cwd) if Some(cwd) == home().as_deref() => "~".into(),
            Some(cwd) => cwd.file_name().map_or("/".into(), |n| n.to_string_lossy().into_owned()),
            None => "shell".into(),
        }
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
/// `ligatures` setting, set once at startup before any row is drawn.
pub static LIGATURES: AtomicBool = AtomicBool::new(true);

/// The grid's text style. The families are named rather than Rune's mono slot, which always
/// turns ligatures off.
pub fn style() -> TextStyle {
    let features = if LIGATURES.load(Ordering::Relaxed) {
        "'calt' 1, 'liga' 1"
    } else {
        "'calt' 0, 'liga' 0, 'clig' 0"
    };
    TextStyle::new(FONT_SIZE, 400.0)
        .family(rune::Family::Named(MONO_FAMILIES))
        .lh(CELL_H)
        .features(features)
}

fn empty_row() -> GridRow {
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
fn chars(p: &PlainRow) -> Vec<char> {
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
fn grid_row(p: &PlainRow, lit: &[(u16, u16, Rgb)], underline: Option<(u16, u16)>) -> GridRow {
    let mut spans: Vec<Span> = p
        .spans
        .iter()
        .map(|t| {
            let mut s = Span::new(t.start, t.end);
            s.color = Some(color(t.fg));
            s.italic = t.italic;
            s.underline = t.underline.map(color);
            if t.bold { s.bold() } else { s }
        })
        .collect();
    if let Some((a, b)) = underline {
        let byte = |col: u16| {
            p.text
                .char_indices()
                .nth(usize::from(col))
                .map_or(p.text.len(), |(i, _)| i)
        };
        let mut s = Span::new(byte(a), byte(b));
        s.underline = Some(color(FG));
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
