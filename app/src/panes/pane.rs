//! One pane: its terminal, starting it and pumping what the terminal thread publishes.

use std::cell::Cell;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use rune::{GridRow, Waker};

use super::rows::{Shaped, chars, empty_row};
use super::*;
use crate::activity::Tracker;
use crate::copymode::CopyMode;
use crate::find::FindBar;
use crate::probe::Place;
use crate::quick::Hit;
use crate::selection::Selection;
use crate::settings::DEFAULT_SCROLLBACK;
use crate::vt::{self, Found, Handle, PlainRow, Viewport};

/// What a pane runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneKind {
    Shell,
    Tool(Tool),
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
    /// The shell runs in this process because the session server could not be had, and the user
    /// has not been told yet.
    pub fell_back: bool,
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
    pub(super) wheel: f32,
    /// The git view, in a pane that shows it instead of a terminal.
    pub git: Option<Box<crate::gitview::View>>,
    /// What the pane is doing, for the tab list and notifications.
    pub(super) tracker: Tracker,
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
            fell_back: false,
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
        self.start_shell(crate::mux::active(), crate::mux::client::ensure_server, wake);
    }

    /// Starts the shell in the server at `socket`, which `restart` brings back when it has left,
    /// or in this process with no socket or when the server cannot be had.
    pub(super) fn start_shell(
        &mut self,
        socket: Option<&Path>,
        restart: impl FnOnce(&Path) -> io::Result<()>,
        wake: Waker,
    ) {
        let in_server = socket.and_then(|socket| {
            self.start_in_server(socket, restart, wake.clone())
                .inspect_err(|e| eprintln!("lena: the session server cannot run this shell: {e}"))
                .ok()
        });
        let started = in_server.map_or_else(
            || {
                let (cols, rows) = self.requested.get();
                vt::spawn(&self.argv, self.start_in.as_deref(), cols, rows, self.scrollback, wake)
            },
            Ok,
        );
        match started {
            Ok(term) => {
                self.session = term.session;
                self.fell_back = socket.is_some() && term.session.is_none();
                self.term = Some(term);
            }
            Err(e) => eprintln!("lena: cannot start the shell: {e}"),
        }
    }

    /// Attaches to the pane's session in the server, or starts one there when it has none or
    /// the session is gone. The server exits when it has had nothing to keep for a while, so when
    /// that fails (it is gone, or it was just leaving) it is started again, once.
    fn start_in_server(
        &self,
        socket: &Path,
        restart: impl FnOnce(&Path) -> io::Result<()>,
        wake: Waker,
    ) -> io::Result<Handle> {
        use crate::mux::client;
        let (cols, rows) = self.requested.get();
        let size = crate::mux::proto::Size {
            cols,
            rows,
            scale: self.scale.get(),
        };
        if let Some(id) = self.session {
            match client::attach(socket, id, size, wake.clone()) {
                Ok(term) => return Ok(term),
                Err(e) => eprintln!("lena: session {id} is gone ({e}); starting a new shell"),
            }
        }
        let dir = self.start_in.as_deref();
        let spawn = |wake| client::spawn(socket, &self.argv, dir, size, self.scrollback, wake);
        spawn(wake.clone()).or_else(|_| {
            // Only a new shell from here: a new server numbers its sessions from the start, so
            // this pane's old number may be another pane's shell.
            restart(socket)?;
            spawn(wake)
        })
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
            if crate::startup::enabled() && self.cursor != (0, 0) {
                crate::startup::output();
            }
        }
        changed
    }

    /// Takes one batch. A selection moves with its lines when output or the wheel moves the
    /// screen through the scrollback, and is dropped when the text under it changes.
    pub(super) fn apply(&mut self, batch: vt::Batch) {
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
}
