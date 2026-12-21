//! The plain data the terminal thread and the UI (or the session server) pass each other: rows,
//! batches, and the requests a [`super::Handle`] sends.

use std::sync::mpsc::Sender;

use ghostty_vt::{key, mouse};

use super::deliver::Delivery;
use crate::activity::Signal;
use crate::blocks::Shown;
use crate::theme::Rgb;

/// One screen row as the UI draws it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct PlainRow {
    pub y: u16,
    pub text: String,
    /// Byte ranges of `text` drawn other than in the default color and plain style.
    pub spans: Vec<TextSpan>,
    /// Column ranges with a background other than the default.
    pub fills: Vec<(u16, u16, Rgb)>,
    /// Wide or multi-codepoint cells drawn on their own: column, width in columns, text, color.
    pub pinned: Vec<(u16, u16, String, Rgb)>,
    /// Column ranges of OSC 8 hyperlinks and their URIs.
    pub links: Vec<(u16, u16, String)>,
}

/// A byte range of a row's text with its color and attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextSpan {
    pub start: usize,
    pub end: usize,
    pub fg: Rgb,
    pub bold: bool,
    pub italic: bool,
    /// The underline's color, when underlined.
    pub underline: Option<Rgb>,
}

/// Rows changed since the last batch, for a screen of `cols` × `rows`.
#[derive(Debug, Clone, PartialEq)]
pub struct Batch {
    pub cols: u16,
    pub rows: u16,
    pub changed: Vec<PlainRow>,
    /// Cursor column and row, when it is visible.
    pub cursor: Option<(u16, u16)>,
    /// Where the screen sits in the scrollback.
    pub viewport: Viewport,
    /// The search results, while a search is open.
    pub found: Option<Found>,
    /// What the output said about the tab's activity since the last batch.
    pub signals: Vec<Signal>,
    /// The command blocks on screen.
    pub blocks: Vec<Shown>,
}

/// The visible rows' place in the scrollback, in rows: `offset` from the top of `total`, `len`
/// on screen. At the bottom when `offset + len == total`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Viewport {
    pub offset: u64,
    pub total: u64,
    pub len: u64,
}

impl Viewport {
    /// Whether the screen shows the newest rows.
    pub fn at_bottom(&self) -> bool {
        self.offset + self.len >= self.total
    }
}

/// What a search found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// Matches in the whole scrollback so far.
    pub total: usize,
    /// The selected match, counted from the oldest as 1, when one is selected.
    pub current: Option<usize>,
    /// Whether the search is still going through the scrollback.
    pub searching: bool,
    /// The matches on screen.
    pub marks: Vec<Mark>,
}

/// The part of a match on one screen row: columns `from..to`, and whether it is the selected
/// match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    pub y: u16,
    pub from: u16,
    pub to: u16,
    pub current: bool,
}

/// A request to move the screen through the scrollback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scroll {
    /// Rows up (negative) or down.
    Lines(isize),
    /// Screens up (negative) or down, keeping one row of the last screen.
    Pages(isize),
    /// To the previous prompt (negative) or the next one, the prompt at the top; past the last
    /// prompt, to the bottom. Needs a shell that marks its prompts with OSC 133.
    Prompts(isize),
    /// To the previous failed command (negative) or the next one, its prompt at the top.
    Failed(isize),
}

/// What of a command block to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockText {
    Command,
    Output,
}

/// A request to the search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Find {
    /// Search for this text; empty clears the matches.
    Query(String),
    /// Select the next older match.
    Next,
    /// Select the next newer match.
    Prev,
    /// End the search.
    Close,
}

/// A key press, as plain data the terminal thread encodes with the terminal's current modes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyInput {
    pub key: key::Key,
    pub text: Option<String>,
    pub unshifted: char,
    pub mods: key::Mods,
}

/// A mouse event for an app that asked for mouse reports, at a position in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MouseInput {
    pub action: mouse::Action,
    /// The button pressed, released or held through a motion; `None` for a motion with no
    /// button down, which only any-motion tracking (1003) reports.
    pub button: Option<mouse::Button>,
    pub x: f32,
    pub y: f32,
    pub mods: key::Mods,
}

/// Wheel travel on a screen that does not scroll through history, at a position in points:
/// `lines` up (negative) or down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WheelInput {
    pub lines: i32,
    pub x: f32,
    pub y: f32,
}

/// What a [`Handle`] asks of its terminal, in this process or, through [`crate::mux`], in the
/// session server.
#[derive(Debug)]
pub(crate) enum ToVt {
    /// Columns, rows and the display's pixels per point.
    Resize(u16, u16, f32),
    Key(KeyInput),
    Text(String),
    Paste(String),
    /// Paste into one run of an agent, or nowhere.
    Deliver(Delivery),
    Mouse(MouseInput),
    Wheel(WheelInput),
    Scroll(Scroll),
    Find(Find),
    /// Apply the current palette and send every row again.
    Repaint,
    Clear,
    /// Read the command or output of block `id`, the last finished one when `None`.
    Read(BlockText, Option<u64>, Sender<Option<String>>),
    /// Type the command of block `id` (the last finished one when `None`) at the prompt again
    /// and run it.
    Rerun(Option<u64>),
    /// End the session: the terminal thread returns and the child is killed.
    Kill,
    /// What the PTY read; it shares the channel with the requests so either wakes the thread.
    Output(Vec<u8>),
    /// The PTY closed: the child exited.
    Eof,
}
