//! The terminal thread. libghostty-vt handles are `!Send`, so the terminal, its key encoder and
//! the PTY writer live on one thread. It parses PTY output and hands the UI plain rows (text,
//! color spans, background fills), which are `Send`; the UI never parses.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ghostty_vt::key::{self, Encoder};
use ghostty_vt::mouse;
use ghostty_vt::render::{CellIterator, Dirty, RowIterator};
use ghostty_vt::screen::TrackedGridRef;
use ghostty_vt::screen::{CellWide, RowSemanticPrompt, Screen as Buffer};
use ghostty_vt::search::{Search, Status};
use ghostty_vt::selection::{FormatOptions, Selection};
use ghostty_vt::style::{Palette, RgbColor, StyleColor, Underline};
use ghostty_vt::terminal::{Mode, Point, PointCoordinate, PointSpace, ScrollViewport};
use ghostty_vt::{RenderState, Terminal, TerminalOptions};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use rune::Waker;

use crate::activity::{OscScanner, Signal};
use crate::blocks::{Blocks, Mark as BlockMark, Shown};
use crate::theme::{Rgb, cell_h, cell_w, p};

/// Pixels per point assumed for the PTY's pixel size until the UI reports the display's.
pub const DEFAULT_SCALE: f32 = 2.0;

/// The longest the thread parses queued output before it publishes a batch.
const PARSE_BUDGET: Duration = Duration::from_millis(4);

/// The longest the thread searches between batches, so a search over a full scrollback never
/// holds up output.
const SEARCH_BUDGET: Duration = Duration::from_millis(2);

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

/// The UI side of a running terminal.
pub struct Handle {
    batches: Receiver<Batch>,
    control: Sender<ToVt>,
    /// Set by the UI once it has taken the last batch, so the thread publishes at most one
    /// batch per frame.
    ready: Arc<AtomicBool>,
    /// Set when the child exits and its last output is published.
    pub exited: Arc<AtomicBool>,
    /// When the PTY last produced output.
    last_output: Arc<Mutex<Option<Instant>>>,
    /// Whether the app on the screen asked for mouse reports.
    mouse_tracking: Arc<AtomicBool>,
    /// Whether the screen scrolls through history: the primary screen without mouse reports.
    scrollable: Arc<AtomicBool>,
    /// The shell's process id.
    pub pid: Option<u32>,
    /// The session this handle is attached to, when the terminal runs in the session server.
    pub session: Option<u64>,
    /// Set by [`Handle::detach`]: dropping the handle then leaves a server session running.
    detached: Arc<AtomicBool>,
}

/// The shared parts a [`Handle`] is made of, for a terminal that runs elsewhere.
pub(crate) struct Parts {
    pub batches: Receiver<Batch>,
    pub control: Sender<ToVt>,
    pub exited: Arc<AtomicBool>,
    pub last_output: Arc<Mutex<Option<Instant>>>,
    pub mouse_tracking: Arc<AtomicBool>,
    pub scrollable: Arc<AtomicBool>,
    pub pid: Option<u32>,
    pub session: u64,
}

impl Drop for Handle {
    /// Ends the terminal: a local one, or a server session unless the handle was detached.
    fn drop(&mut self) {
        if self.session.is_none() || !self.detached.load(Ordering::Acquire) {
            let _ = self.control.send(ToVt::Kill);
        }
    }
}

impl Handle {
    /// A handle on a terminal that runs in the session server.
    pub(crate) fn from_parts(parts: Parts) -> Self {
        Handle {
            batches: parts.batches,
            control: parts.control,
            ready: Arc::new(AtomicBool::new(true)),
            exited: parts.exited,
            last_output: parts.last_output,
            mouse_tracking: parts.mouse_tracking,
            scrollable: parts.scrollable,
            pid: parts.pid,
            session: Some(parts.session),
            detached: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Leaves a server session running when this handle drops; no effect on a local terminal.
    pub fn detach(&self) {
        self.detached.store(true, Ordering::Release);
    }

    pub fn try_recv(&self) -> Option<Batch> {
        let batch = self.batches.try_recv().ok();
        if batch.is_some() {
            self.ready.store(true, Ordering::Release);
        }
        batch
    }

    /// Resizes the screen to `cols` × `rows` on a display of `scale` pixels per point, which
    /// sets the pixel size apps read from the PTY.
    pub fn resize(&self, cols: u16, rows: u16, scale: f32) {
        let _ = self.control.send(ToVt::Resize(cols, rows, scale));
    }

    pub fn key(&self, input: KeyInput) {
        *self.last_output.lock().unwrap() = Some(Instant::now());
        let _ = self.control.send(ToVt::Key(input));
    }

    /// Sends text an input method composed (a dead key's accent, a CJK conversion) as typed.
    pub fn text(&self, text: String) {
        *self.last_output.lock().unwrap() = Some(Instant::now());
        let _ = self.control.send(ToVt::Text(text));
    }

    /// Sends `text` as a paste, bracketed when the app asked for it.
    pub fn paste(&self, text: String) {
        *self.last_output.lock().unwrap() = Some(Instant::now());
        let _ = self.control.send(ToVt::Paste(text));
    }

    /// Reports a mouse event to the app on the screen.
    pub fn mouse(&self, input: MouseInput) {
        let _ = self.control.send(ToVt::Mouse(input));
    }

    /// Sends wheel travel to the app on a screen that does not scroll through history.
    pub fn wheel(&self, input: WheelInput) {
        let _ = self.control.send(ToVt::Wheel(input));
    }

    /// Whether the app on the screen asked for mouse reports, so a drag goes to it rather than
    /// selecting.
    pub fn mouse_tracking(&self) -> bool {
        self.mouse_tracking.load(Ordering::Acquire)
    }

    /// Moves the screen through the scrollback.
    pub fn scroll(&self, scroll: Scroll) {
        let _ = self.control.send(ToVt::Scroll(scroll));
    }

    /// Searches the scrollback.
    pub fn find(&self, find: Find) {
        let _ = self.control.send(ToVt::Find(find));
    }

    /// Clears the screen and the scrollback, then sends Ctrl+L so the shell draws its prompt
    /// again (and a full-screen app redraws). On the alternate screen only the scrollback goes.
    pub fn clear(&self) {
        *self.last_output.lock().unwrap() = Some(Instant::now());
        let _ = self.control.send(ToVt::Clear);
    }

    /// Whether the wheel and Shift+PageUp/PageDown scroll through history: false on the
    /// alternate screen and while the app asked for mouse reports.
    /// Applies the current palette and sends every row again.
    pub fn repaint(&self) {
        let _ = self.control.send(ToVt::Repaint);
    }

    /// Sends a request as it is, for the session server, which forwards its clients' requests.
    pub(crate) fn send(&self, msg: ToVt) {
        let _ = self.control.send(msg);
    }

    /// The command line or the output of block `id`, the last finished one when `None`. Waits
    /// briefly for the terminal thread, which holds the scrollback.
    pub fn block_text(&self, what: BlockText, id: Option<u64>) -> Option<String> {
        let (tx, rx) = channel();
        self.control.send(ToVt::Read(what, id, tx)).ok()?;
        rx.recv_timeout(Duration::from_millis(250)).ok().flatten()
    }

    /// Runs the command of block `id` (the last finished one when `None`) again, when the shell
    /// waits at its prompt.
    pub fn rerun(&self, id: Option<u64>) {
        *self.last_output.lock().unwrap() = Some(Instant::now());
        let _ = self.control.send(ToVt::Rerun(id));
    }

    pub fn scrollable(&self) -> bool {
        self.scrollable.load(Ordering::Acquire)
    }

    /// Whether the PTY has produced output and then been quiet for `quiet`, counting a key as
    /// output since its echo is on the way.
    pub fn is_quiet(&self, quiet: Duration) -> bool {
        self.last_output.lock().unwrap().is_some_and(|t| t.elapsed() >= quiet)
    }
}

/// The folder a new shell starts in: `cwd` when given, else the home folder, else the app's own.
/// An app opened from the Finder or the Dock runs in `/`, so its own folder comes last.
pub fn start_dir(cwd: Option<&std::path::Path>, home: Option<std::path::PathBuf>) -> Option<std::path::PathBuf> {
    cwd.map(std::path::Path::to_path_buf)
        .or(home)
        .or_else(|| std::env::current_dir().ok())
}

/// Starts `argv` (the login shell when empty) in `cwd` (see [`start_dir`] when `None`) on a PTY of
/// `cols` × `rows` and the terminal thread that feeds it. `wake` is called whenever a batch is
/// ready. Dropping the handle ends the terminal thread and kills the child.
pub fn spawn(
    argv: &[String],
    cwd: Option<&std::path::Path>,
    cols: u16,
    rows: u16,
    scrollback: usize,
    wake: Waker,
) -> std::io::Result<Handle> {
    let pty = native_pty_system()
        .openpty(pty_size(cols, rows, DEFAULT_SCALE))
        .map_err(std::io::Error::other)?;
    let mut cmd = match argv.split_first() {
        Some((program, args)) => {
            let mut cmd = CommandBuilder::new(program);
            cmd.args(args);
            cmd
        }
        None => {
            let mut cmd = CommandBuilder::new_default_prog();
            crate::shell::integrate(&mut cmd);
            cmd
        }
    };
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    if let Some(dir) = start_dir(cwd, crate::tab::home()) {
        cmd.cwd(dir);
    }
    let mut child = pty.slave.spawn_command(cmd).map_err(std::io::Error::other)?;
    drop(pty.slave);

    let (batch_tx, batches) = channel();
    let (control, control_rx) = channel();
    let ready = Arc::new(AtomicBool::new(true));
    let exited = Arc::new(AtomicBool::new(false));
    let last_output = Arc::new(Mutex::new(None));
    let mouse_tracking = Arc::new(AtomicBool::new(false));
    let scrollable = Arc::new(AtomicBool::new(true));
    let handle = Handle {
        batches,
        control,
        ready: ready.clone(),
        exited: exited.clone(),
        last_output: last_output.clone(),
        mouse_tracking: mouse_tracking.clone(),
        scrollable: scrollable.clone(),
        pid: child.process_id(),
        session: None,
        detached: Arc::new(AtomicBool::new(false)),
    };

    let master = pty.master;
    let mut reader = master.try_clone_reader().map_err(std::io::Error::other)?;
    let output = handle.control.clone();
    std::thread::Builder::new().name("pty-reader".into()).spawn(move || {
        let mut buf = vec![0; 1 << 16];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 || output.send(ToVt::Output(buf[..n].to_vec())).is_err() {
                break;
            }
        }
        let _ = output.send(ToVt::Eof);
    })?;
    std::thread::Builder::new().name("terminal".into()).spawn(move || {
        let shared = Shared {
            batches: batch_tx,
            ready,
            wake: wake.clone(),
            last_output,
            mouse_tracking,
            scrollable,
        };
        if let Err(e) = run(master, (cols, rows, scrollback), &control_rx, &shared) {
            eprintln!("terminal: {e}");
        }
        let _ = child.kill();
        exited.store(true, Ordering::Release);
        wake();
    })?;
    Ok(handle)
}

fn pty_size(cols: u16, rows: u16, scale: f32) -> PtySize {
    let (cell_w, cell_h) = cell_px(scale);
    PtySize {
        rows,
        cols,
        pixel_width: (u32::from(cols) * cell_w).min(u32::from(u16::MAX)) as u16,
        pixel_height: (u32::from(rows) * cell_h).min(u32::from(u16::MAX)) as u16,
    }
}

/// A cell's width and height in pixels on a display of `scale` pixels per point.
fn cell_px(scale: f32) -> (u32, u32) {
    ((cell_w() * scale).round() as u32, (cell_h() * scale).round() as u32)
}

struct Shared {
    batches: Sender<Batch>,
    ready: Arc<AtomicBool>,
    wake: Waker,
    last_output: Arc<Mutex<Option<Instant>>>,
    mouse_tracking: Arc<AtomicBool>,
    scrollable: Arc<AtomicBool>,
}

fn run(
    master: Box<dyn MasterPty + Send>,
    (cols, rows, scrollback): (u16, u16, usize),
    control: &Receiver<ToVt>,
    shared: &Shared,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut writer = master.take_writer()?;
    let mut screen = Screen::new(cols, rows, scrollback)?;
    let mut encoder = Encoder::new()?;
    let mut mice = mouse::Encoder::new()?;
    let mut scale = DEFAULT_SCALE;
    let mut dirty = true;
    let mut eof = false;
    let mut osc = OscScanner::default();
    let mut signals = Vec::new();
    while !eof {
        let mut output = false;
        let mut next = match control.recv_timeout(PARSE_BUDGET) {
            Ok(msg) => Some(msg),
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Err(RecvTimeoutError::Timeout) => None,
        };
        let start = Instant::now();
        while let Some(msg) = next.take() {
            match msg {
                ToVt::Output(b) => {
                    screen.write(&b, &mut osc, &mut signals);
                    output = true;
                }
                ToVt::Eof => eof = true,
                ToVt::Resize(c, r, s) => {
                    scale = s;
                    let (cell_w, cell_h) = cell_px(scale);
                    screen.term.resize(c, r, cell_w, cell_h)?;
                    master.resize(pty_size(c, r, scale))?;
                    dirty = true;
                }
                ToVt::Key(input) => {
                    dirty |= screen.jump_to_bottom();
                    let out = encode(&mut encoder, &screen.term, &input)?;
                    writer.write_all(&out)?;
                }
                ToVt::Text(text) => {
                    dirty |= screen.jump_to_bottom();
                    writer.write_all(text.as_bytes())?;
                }
                ToVt::Paste(text) => {
                    dirty |= screen.jump_to_bottom();
                    writer.write_all(&paste(&screen.term, text)?)?;
                }
                ToVt::Scroll(scroll) => {
                    screen.scroll(scroll)?;
                    dirty = true;
                }
                ToVt::Repaint => {
                    screen.colors()?;
                    screen.full = true;
                    dirty = true;
                }
                ToVt::Find(find) => {
                    screen.find(find)?;
                    dirty = true;
                }
                ToVt::Clear => {
                    screen.clear();
                    writer.write_all(b"\x0c")?;
                    dirty = true;
                }
                ToVt::Read(what, id, reply) => {
                    let _ = reply.send(screen.block_text(what, id));
                }
                ToVt::Rerun(id) => {
                    let command = screen
                        .blocks
                        .at_prompt()
                        .and(screen.blocks.pick(id))
                        .and_then(|b| b.command.clone());
                    if let Some(command) = command.filter(|c| !c.is_empty()) {
                        dirty |= screen.jump_to_bottom();
                        writer.write_all(format!("\x15{command}\r").as_bytes())?;
                    }
                }
                ToVt::Kill => return Ok(()),
                ToVt::Mouse(input) => writer.write_all(&report(&mut mice, &screen.term, &input, scale)?)?,
                ToVt::Wheel(input) => {
                    writer.write_all(&wheel(&mut mice, &mut encoder, &screen.term, &input, scale)?)?;
                }
            }
            // Take what else is queued, within the parse budget, before publishing.
            if start.elapsed() < PARSE_BUDGET {
                next = match control.try_recv() {
                    Ok(msg) => Some(msg),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                };
            }
        }
        if output {
            *shared.last_output.lock().unwrap() = Some(Instant::now());
            let tracking = screen.term.is_mouse_tracking().unwrap_or(false);
            shared.mouse_tracking.store(tracking, Ordering::Release);
            let primary = screen.term.active_screen().is_ok_and(|s| s == Buffer::Primary);
            shared.scrollable.store(primary && !tracking, Ordering::Release);
            screen.feed();
            screen.sync_lines();
            dirty = true;
        }
        for event in screen.term.events() {
            use ghostty_vt::terminal::Event;
            match event {
                Event::PtyWrite(reply) => writer.write_all(&reply)?,
                Event::Bell => signals.push(Signal::Bell),
                Event::TitleChanged(title) => signals.push(Signal::Title(title)),
                Event::DesktopNotification { title, body } => signals.push(Signal::Notify { title, body }),
                _ => {}
            }
        }
        dirty |= !signals.is_empty();
        writer.flush()?;
        dirty |= screen.search_step()?;
        if (dirty || eof) && shared.ready.swap(false, Ordering::AcqRel) {
            let mut batch = screen.changed()?;
            batch.signals = std::mem::take(&mut signals);
            if shared.batches.send(batch).is_err() {
                return Ok(());
            }
            (shared.wake)();
            dirty = false;
        }
    }
    Ok(())
}

fn encode(encoder: &mut Encoder, term: &Terminal, input: &KeyInput) -> ghostty_vt::error::Result<Vec<u8>> {
    let mut event = key::Event::new()?;
    event
        .set_action(key::Action::Press)
        .set_key(input.key)
        .set_mods(input.mods)
        .set_utf8(input.text.clone())
        .set_unshifted_codepoint(input.unshifted);
    let mut out = Vec::new();
    encoder
        .set_options_from_terminal(term)
        .set_macos_option_as_alt(key::OptionAsAlt::True)
        .encode_to_vec(&event, &mut out)?;
    if out.is_empty()
        && let Some(text) = &input.text
    {
        out.extend_from_slice(text.as_bytes());
    }
    Ok(out)
}

/// `text` as the app expects a paste: any bracketed-paste markers inside it removed so the
/// paste cannot end itself early, other control bytes blanked, and wrapped in bracketed-paste
/// markers when the app turned them on (?2004), otherwise with newlines sent as returns.
fn paste(term: &Terminal, text: String) -> ghostty_vt::error::Result<Vec<u8>> {
    let bracketed = term.mode(Mode::BRACKETED_PASTE)?;
    let mut data = strip_paste_markers(text).into_bytes();
    let mut out = vec![0; data.len() + 16];
    let n = ghostty_vt::paste::encode(&mut data, bracketed, &mut out)?;
    out.truncate(n);
    Ok(out)
}

/// `text` without the bracketed-paste start and end markers, removed until none is left so
/// removing one cannot join the halves of another.
fn strip_paste_markers(mut text: String) -> String {
    while let Some(at) = text.find("\x1b[201~").or_else(|| text.find("\x1b[200~")) {
        text.replace_range(at..at + 6, "");
    }
    text
}

/// The bytes that report `input` in the mouse mode and format the app asked for; empty when
/// it asked for none.
fn report(
    encoder: &mut mouse::Encoder,
    term: &Terminal,
    input: &MouseInput,
    scale: f32,
) -> ghostty_vt::error::Result<Vec<u8>> {
    let (cols, rows) = (u32::from(term.cols()?), u32::from(term.rows()?));
    let (cell_w, cell_h) = cell_px(scale);
    let mut event = mouse::Event::new()?;
    event
        .set_action(input.action)
        .set_button(input.button)
        .set_mods(input.mods)
        .set_position(mouse::Position {
            x: input.x * scale,
            y: input.y * scale,
        });
    let mut out = Vec::new();
    encoder
        .set_options_from_terminal(term)
        .set_size(mouse::EncoderSize {
            screen_width: cols * cell_w,
            screen_height: rows * cell_h,
            cell_width: cell_w,
            cell_height: cell_h,
            padding_top: 0,
            padding_bottom: 0,
            padding_right: 0,
            padding_left: 0,
        })
        .set_any_button_pressed(input.action == mouse::Action::Motion && input.button.is_some())
        .encode_to_vec(&event, &mut out)?;
    Ok(out)
}

/// The bytes for wheel travel: wheel button reports (4 up, 5 down) when the app asked for
/// mouse reports, otherwise arrow keys on the alternate screen as xterm's alternate scroll
/// does, so pagers and editors without mouse support still scroll; nothing on the primary
/// screen.
fn wheel(
    mice: &mut mouse::Encoder,
    keys: &mut Encoder,
    term: &Terminal,
    input: &WheelInput,
    scale: f32,
) -> ghostty_vt::error::Result<Vec<u8>> {
    let mut out = Vec::new();
    let up = input.lines < 0;
    if term.is_mouse_tracking()? {
        let press = MouseInput {
            action: mouse::Action::Press,
            button: Some(if up { mouse::Button::Four } else { mouse::Button::Five }),
            x: input.x,
            y: input.y,
            mods: key::Mods::empty(),
        };
        for _ in 0..input.lines.unsigned_abs() {
            out.extend(report(mice, term, &press, scale)?);
        }
    } else if term.active_screen()? == Buffer::Alternate {
        let arrow = KeyInput {
            key: if up { key::Key::ArrowUp } else { key::Key::ArrowDown },
            text: None,
            unshifted: '\0',
            mods: key::Mods::empty(),
        };
        for _ in 0..input.lines.unsigned_abs() {
            out.extend(encode(keys, term, &arrow)?);
        }
    }
    Ok(out)
}

/// The terminal and the iterators that read it.
struct Screen {
    term: Terminal,
    render: RenderState,
    rows: RowIterator,
    cells: CellIterator,
    /// Cursor row drawn in the last batch, redrawn when the cursor leaves it.
    cursor_row: Option<u16>,
    /// The viewport sent in the last batch; every row is sent again when it moves.
    viewport: Viewport,
    /// The open search, if any.
    search: Option<Search>,
    /// Send every row in the next batch, as after a palette change.
    full: bool,
    /// The command blocks, in absolute lines.
    blocks: Blocks,
    /// The absolute line of the scrollback's first row.
    first: u64,
    /// A row that follows the scrollback as it is trimmed, and its absolute line, which keeps
    /// [`Self::first`] right.
    anchor: Option<(TrackedGridRef, u64)>,
}

impl Screen {
    /// A terminal of `cols` × `rows` that keeps about `scrollback` rows of history.
    fn new(cols: u16, rows: u16, scrollback: usize) -> ghostty_vt::error::Result<Self> {
        let mut term = Terminal::new(TerminalOptions {
            cols,
            rows,
            max_scrollback: if scrollback == 0 { 0 } else { usize::MAX },
        })?;
        if scrollback > 0 {
            term.set_scrollback_max_lines(Some(scrollback))?;
        }
        let mut screen = Self {
            term,
            render: RenderState::new()?,
            rows: RowIterator::new()?,
            cells: CellIterator::new()?,
            cursor_row: None,
            viewport: Viewport::default(),
            search: None,
            full: false,
            blocks: Blocks::default(),
            first: 0,
            anchor: None,
        };
        screen.colors()?;
        Ok(screen)
    }

    /// Sets the terminal's default colors and palette from the theme in use.
    fn colors(&mut self) -> ghostty_vt::error::Result<()> {
        let term = &mut self.term;
        let p = p();
        term.set_default_fg_color(Some(rgb(p.fg)))?;
        term.set_default_bg_color(Some(rgb(p.bg)))?;
        term.set_default_cursor_color(Some(rgb(p.cursor)))?;
        let mut palette = term.default_color_palette()?;
        for (slot, c) in palette.0.iter_mut().zip(p.ansi) {
            *slot = rgb(c);
        }
        term.set_default_color_palette(Some(Palette(palette.0)))?;
        Ok(())
    }

    /// Moves the screen to the newest rows; true when it was scrolled back.
    fn jump_to_bottom(&mut self) -> bool {
        if self.term.is_viewport_active().unwrap_or(true) {
            return false;
        }
        self.term.scroll_viewport(ScrollViewport::Bottom);
        true
    }

    /// Erases the scrollback, and the screen too on the primary screen, the cursor going home.
    fn clear(&mut self) {
        self.term.scroll_viewport(ScrollViewport::Bottom);
        if self.term.active_screen().is_ok_and(|s| s == Buffer::Primary) {
            self.term.vt_write(b"\x1b[H\x1b[2J");
        }
        self.term.vt_write(b"\x1b[3J");
        self.blocks.clear();
        self.sync_lines();
    }

    /// Writes PTY output to the terminal, stopping at each OSC 133 mark to note it where the
    /// cursor stands.
    fn write(&mut self, bytes: &[u8], osc: &mut OscScanner, signals: &mut Vec<Signal>) {
        let mut rest = bytes;
        while !rest.is_empty() {
            let (n, mark) = osc.feed_until_mark(rest, signals);
            self.term.vt_write(&rest[..n]);
            rest = &rest[n..];
            if let Some(mark) = mark {
                self.on_mark(mark);
            }
        }
    }

    fn primary(&self) -> bool {
        self.term.active_screen().is_ok_and(|s| s == Buffer::Primary)
    }

    /// Notes an OSC 133 mark at the cursor, on the primary screen.
    fn on_mark(&mut self, mark: BlockMark) {
        if !self.primary() {
            return;
        }
        self.sync_lines();
        let Some(at) = self.cursor_line() else { return };
        let cols = self.term.cols().unwrap_or(1);
        let (term, first) = (&self.term, self.first);
        self.blocks.mark(mark, at, Instant::now(), |from, to| {
            text(term, first, from, (to - 1, cols.saturating_sub(1))).unwrap_or_default()
        });
    }

    /// The cursor's absolute line and column.
    fn cursor_line(&self) -> Option<(u64, u16)> {
        let total = self.term.total_rows().ok()? as u64;
        let rows = u64::from(self.term.rows().ok()?);
        let (x, y) = (self.term.cursor_x().ok()?, u64::from(self.term.cursor_y().ok()?));
        Some((self.first + total.saturating_sub(rows) + y, x))
    }

    /// Brings [`Self::first`] up to date with the rows trimmed off the top of the scrollback
    /// since the last call, drops the blocks they held, and anchors again at the cursor's row.
    /// Costs one walk of the scrollback's pages, so it runs once per read of output, not per
    /// frame.
    fn sync_lines(&mut self) {
        if !self.primary() {
            return;
        }
        if let Some((anchor, line)) = &self.anchor {
            match anchor.point(PointSpace::Screen) {
                Ok(Some(p)) => self.first = line.saturating_sub(u64::from(p.y)),
                // The anchored row went, along with everything above it: more output than the
                // scrollback holds arrived at once. The blocks went with it, and lines count on
                // from past it.
                _ => {
                    self.blocks.clear();
                    self.first = line + 1;
                }
            }
        }
        let Ok(y) = self.term.cursor_y() else { return };
        let Some((line, _)) = self.cursor_line() else { return };
        self.anchor = self
            .term
            .track_grid_ref(Point::Active(PointCoordinate { x: 0, y: u32::from(y) }))
            .ok()
            .map(|r| (r, line));
        self.blocks.trim(self.first);
    }

    /// The command line or the output of block `id`, the last finished one when `None`.
    fn block_text(&self, what: BlockText, id: Option<u64>) -> Option<String> {
        let block = self.blocks.pick(id)?;
        match what {
            BlockText::Command => block.command.clone(),
            BlockText::Output => {
                let (from, to) = block.output_lines()?;
                if to <= from {
                    return Some(String::new());
                }
                let cols = self.term.cols().ok()?;
                text(&self.term, self.first, (from, 0), (to - 1, cols.saturating_sub(1)))
            }
        }
    }

    /// The command blocks on the screen.
    fn shown_blocks(&self, viewport: Viewport) -> Vec<Shown> {
        if !self.primary() {
            return Vec::new();
        }
        let cursor = self.cursor_line().map_or(u64::MAX - 1, |(line, _)| line);
        self.blocks.shown(self.first + viewport.offset, viewport.len, cursor)
    }

    fn scroll(&mut self, scroll: Scroll) -> ghostty_vt::error::Result<()> {
        let page = self.term.rows()?.saturating_sub(1).max(1) as isize;
        self.term.scroll_viewport(match scroll {
            Scroll::Lines(n) => ScrollViewport::Delta(n),
            Scroll::Pages(n) => ScrollViewport::Delta(n * page),
            Scroll::Prompts(n) => match self.prompt(n)? {
                Some(row) => ScrollViewport::Row(row as usize),
                None if n > 0 => ScrollViewport::Bottom,
                None => return Ok(()),
            },
            Scroll::Failed(n) => {
                let Some(top) = self.top()? else { return Ok(()) };
                // From the bottom, the newest failure counts as above, even when on screen.
                let line = match self.cursor_line() {
                    Some((cursor, _)) if n < 0 && self.term.is_viewport_active().unwrap_or(true) => cursor + 1,
                    _ => self.first + u64::from(top),
                };
                match self.blocks.failed(line, n < 0) {
                    Some(b) if b.prompt >= self.first => ScrollViewport::Row((b.prompt - self.first) as usize),
                    _ => return Ok(()),
                }
            }
        });
        Ok(())
    }

    /// The screen row of the `n`th prompt above (negative) or below the top of the viewport.
    fn prompt(&self, n: isize) -> ghostty_vt::error::Result<Option<u32>> {
        let Some(top) = self.top()? else { return Ok(None) };
        let total = self.term.total_rows()? as u32;
        let marked = |y: u32| -> bool {
            self.term
                .grid_ref(Point::Screen(PointCoordinate { x: 0, y }))
                .and_then(|r| r.row()?.semantic_prompt())
                .is_ok_and(|p| p == RowSemanticPrompt::Prompt)
        };
        let starts = |y: &u32| marked(*y) && (*y == 0 || !marked(*y - 1));
        let found = if n < 0 {
            (0..top).rev().filter(starts).nth(n.unsigned_abs() - 1)
        } else {
            (top + 1..total).filter(starts).nth(n.unsigned_abs().saturating_sub(1))
        };
        Ok(found)
    }

    fn find(&mut self, find: Find) -> ghostty_vt::error::Result<()> {
        match find {
            Find::Query(text) => {
                let search = match &mut self.search {
                    Some(search) => search,
                    None => self.search.insert(Search::new(&self.term)?),
                };
                search.set_needle(&self.term, (!text.is_empty()).then_some(text.as_str()))?;
                search.feed(&self.term)?;
            }
            Find::Next | Find::Prev => {
                if let Some(search) = &mut self.search {
                    search.run(&self.term)?;
                    if find == Find::Next {
                        search.select_next(&self.term)?;
                    } else {
                        search.select_prev(&self.term)?;
                    }
                }
            }
            Find::Close => self.search = None,
        }
        Ok(())
    }

    /// Lets the open search see output written since it last looked.
    fn feed(&mut self) {
        if let Some(search) = &mut self.search {
            search.feed(&self.term).ok();
        }
    }

    /// Searches for up to [`SEARCH_BUDGET`]; true when the search is still going, so the
    /// results the next batch carries have changed.
    fn search_step(&mut self) -> ghostty_vt::error::Result<bool> {
        let Some(search) = &mut self.search else {
            return Ok(false);
        };
        let start = Instant::now();
        let mut status = search.status()?;
        let busy = status != Status::Complete;
        while status != Status::Complete && start.elapsed() < SEARCH_BUDGET {
            status = match status {
                Status::FeedRequired => {
                    search.feed(&self.term)?;
                    search.tick()?
                }
                _ => search.tick()?,
            };
        }
        Ok(busy)
    }

    /// The search results on screen, in screen rows.
    fn found(&self, cols: u16) -> ghostty_vt::error::Result<Option<Found>> {
        let Some(search) = &self.search else { return Ok(None) };
        if search.needle()?.is_none() {
            return Ok(Some(Found::default()));
        }
        let total = search.total_matches()?;
        let selected = search.selected_match(&self.term)?;
        let mut marks = Vec::new();
        for m in search.viewport_matches(&self.term)? {
            let current = match &selected {
                Some(s) => m.equals(&self.term, s)?,
                None => false,
            };
            self.mark(&m, cols, current, &mut marks)?;
        }
        Ok(Some(Found {
            total,
            current: search.selected_index()?.map(|i| total.saturating_sub(i)),
            searching: search.status()? != Status::Complete,
            marks,
        }))
    }

    /// Adds the screen rows `m` covers to `marks`, clipped to the screen.
    fn mark(
        &self,
        m: &Selection<'_>,
        cols: u16,
        current: bool,
        marks: &mut Vec<Mark>,
    ) -> ghostty_vt::error::Result<()> {
        let rows = u32::from(self.term.rows()?);
        let at = |r| self.term.point_from_grid_ref(r, PointSpace::Screen);
        let (Some(a), Some(b), Some(top)) = (at(&m.start())?, at(&m.end())?, self.top()?) else {
            return Ok(());
        };
        for y in a.y.max(top)..=b.y.min(top + rows - 1) {
            let from = if y == a.y { a.x } else { 0 };
            let to = if y == b.y { b.x + 1 } else { cols };
            marks.push(Mark {
                y: (y - top) as u16,
                from,
                to: to.min(cols),
                current,
            });
        }
        Ok(())
    }

    /// The screen row of the top of the viewport.
    fn top(&self) -> ghostty_vt::error::Result<Option<u32>> {
        let origin = Point::Viewport(PointCoordinate { x: 0, y: 0 });
        let r = self.term.grid_ref(origin)?;
        Ok(self.term.point_from_grid_ref(&r, PointSpace::Screen)?.map(|p| p.y))
    }

    /// Rows that changed since the last call, the cursor drawn as an inverted cell.
    fn changed(&mut self) -> ghostty_vt::error::Result<Batch> {
        let cols = self.term.cols()?;
        let rows = self.term.rows()?;
        let bar = self.term.scrollbar()?;
        let viewport = Viewport {
            offset: bar.offset,
            total: bar.total,
            len: bar.len,
        };
        let moved = std::mem::replace(&mut self.viewport, viewport) != viewport;
        let found = self.found(cols)?;
        let snap = self.render.update(&self.term)?;
        let full = std::mem::take(&mut self.full) || moved || snap.dirty()? == Dirty::Full;
        let cursor = match snap.cursor_viewport()? {
            Some(c) if snap.cursor_visible()? => Some((c.x, c.y)),
            _ => None,
        };
        let previous = std::mem::replace(&mut self.cursor_row, cursor.map(|c| c.1));
        let mut it = self.rows.update(&snap)?;
        let mut changed = Vec::new();
        let mut cells: Vec<Cell> = Vec::with_capacity(usize::from(cols));
        let mut y = 0u16;
        while let Some(row) = it.next() {
            let has_cursor = cursor.is_some_and(|c| c.1 == y);
            if full || row.dirty().unwrap_or(true) || has_cursor || previous == Some(y) {
                cells.clear();
                let linked = row.raw_row().and_then(|r| r.has_hyperlink()).unwrap_or(false);
                let mut links: Vec<(u16, u16, String)> = Vec::new();
                let mut ci = self.cells.update(row)?;
                while let Some(cell) = ci.next() {
                    let x = cells.len() as u16;
                    if linked
                        && cell.raw_cell().and_then(|c| c.has_hyperlink()).unwrap_or(false)
                        && let Some(uri) = hyperlink(&self.term, x, y)
                    {
                        match links.last_mut() {
                            Some((_, end, last)) if *end == x && *last == uri => *end = x + 1,
                            _ => links.push((x, x + 1, uri)),
                        }
                    }
                    cells.push(read_cell(cell)?);
                }
                if let Some((x, _)) = cursor.filter(|_| has_cursor)
                    && let Some(c) = cells.get_mut(usize::from(x))
                {
                    c.fg = c.bg;
                    c.bg = p().cursor;
                }
                changed.push(PlainRow {
                    links,
                    ..plain_row(y, &cells)
                });
                row.set_dirty(false).ok();
            }
            y += 1;
        }
        snap.clean().ok();
        Ok(Batch {
            cols,
            rows,
            changed,
            cursor,
            viewport,
            found,
            signals: Vec::new(),
            blocks: self.shown_blocks(viewport),
        })
    }
}

/// The text from absolute line and column `from` to `to`, both included, soft-wrapped lines
/// joined and trailing blanks trimmed; `first` is the absolute line of the scrollback's first
/// row. `None` when either end has left the scrollback.
fn text(term: &Terminal, first: u64, from: (u64, u16), to: (u64, u16)) -> Option<String> {
    let at = |(line, x): (u64, u16)| {
        let y = u32::try_from(line.checked_sub(first)?).ok()?;
        term.grid_ref(Point::Screen(PointCoordinate { x, y })).ok()
    };
    let selection = Selection::new(at(from)?, at(to)?, false);
    let options = FormatOptions::new()
        .with_selection(&selection)
        .with_unwrap(true)
        .with_trim(true);
    let bytes = term.format_selection_alloc(options).ok()??;
    Some(String::from_utf8_lossy(&bytes).trim_end().to_string())
}

/// The URI of the OSC 8 hyperlink on the viewport cell at `x`, `y`.
fn hyperlink(term: &Terminal, x: u16, y: u16) -> Option<String> {
    let cell = term
        .grid_ref(Point::Viewport(PointCoordinate { x, y: u32::from(y) }))
        .ok()?;
    let mut buf = vec![0; 256];
    let n = match cell.hyperlink_uri(&mut buf) {
        Err(ghostty_vt::error::Error::OutOfSpace { required }) => {
            buf.resize(required, 0);
            cell.hyperlink_uri(&mut buf).ok()?
        }
        r => r.ok()?,
    };
    buf.truncate(n);
    String::from_utf8(buf).ok().filter(|s| !s.is_empty())
}

fn rgb(c: Rgb) -> RgbColor {
    RgbColor {
        r: c[0],
        g: c[1],
        b: c[2],
    }
}

/// One cell, resolved to what the UI draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    pub fg: Rgb,
    pub bg: Rgb,
    pub bold: bool,
    pub italic: bool,
    /// The underline's color, when underlined.
    pub underline: Option<Rgb>,
    pub wide: bool,
}

fn read_cell(cell: &ghostty_vt::render::CellIteration<'_>) -> ghostty_vt::error::Result<Cell> {
    let style = cell.style()?;
    let to = |c: RgbColor| [c.r, c.g, c.b];
    let mut fg = cell.fg_color()?.map_or(p().fg, to);
    let mut bg = cell.bg_color()?.map_or(p().bg, to);
    if style.inverse {
        std::mem::swap(&mut fg, &mut bg);
    }
    if style.faint {
        fg = mix(fg, bg);
    }
    let underline = (style.underline != Underline::None).then(|| match style.underline_color {
        StyleColor::Rgb(c) => to(c),
        StyleColor::Palette(i) => p().ansi.get(usize::from(i.0)).copied().unwrap_or(fg),
        StyleColor::None => fg,
    });
    let wide = cell.raw_cell().and_then(|c| c.wide()).unwrap_or(CellWide::Narrow);
    let mut text = String::new();
    if !style.invisible && !matches!(wide, CellWide::SpacerTail | CellWide::SpacerHead) {
        cell.graphemes_utf8(&mut text)?;
    }
    Ok(Cell {
        text,
        fg,
        bg,
        bold: style.bold,
        italic: style.italic,
        underline,
        wide: wide == CellWide::Wide,
    })
}

/// The color halfway between `a` and `b`: dim text over its background.
fn mix(a: Rgb, b: Rgb) -> Rgb {
    let half = |i: usize| ((u16::from(a[i]) + u16::from(b[i])) / 2) as u8;
    [half(0), half(1), half(2)]
}

/// Turns a row of cells into one line of text with color spans and background fills. Wide and
/// multi-codepoint cells become pinned cells over a space, so every column stays one cell wide.
pub fn plain_row(y: u16, cells: &[Cell]) -> PlainRow {
    let mut text = String::with_capacity(cells.len());
    let mut starts = Vec::with_capacity(cells.len());
    let mut pinned = Vec::new();
    for (x, c) in cells.iter().enumerate() {
        starts.push(text.len());
        if c.wide || c.text.chars().count() > 1 {
            pinned.push((x as u16, if c.wide { 2 } else { 1 }, c.text.clone(), c.fg));
            text.push(' ');
        } else if c.text.is_empty() {
            text.push(' ');
        } else {
            text.push_str(&c.text);
        }
    }
    let end = |j: usize| starts.get(j).copied().unwrap_or(text.len());
    let mut spans = Vec::new();
    let same =
        |a: &Cell, b: &Cell| a.fg == b.fg && a.bold == b.bold && a.italic == b.italic && a.underline == b.underline;
    for (i, j) in runs(cells, same) {
        let c = &cells[i];
        if c.fg != p().fg || c.bold || c.italic || c.underline.is_some() {
            spans.push(TextSpan {
                start: starts[i],
                end: end(j),
                fg: c.fg,
                bold: c.bold,
                italic: c.italic,
                underline: c.underline,
            });
        }
    }
    let mut fills = Vec::new();
    for (i, j) in runs(cells, |a, b| a.bg == b.bg) {
        if cells[i].bg != p().bg {
            fills.push((i as u16, j as u16, cells[i].bg));
        }
    }
    PlainRow {
        y,
        text,
        spans,
        fills,
        pinned,
        links: Vec::new(),
    }
}

/// Half-open index ranges of consecutive cells that `same` groups together.
fn runs(cells: &[Cell], same: impl Fn(&Cell, &Cell) -> bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < cells.len() {
        let mut j = i + 1;
        while j < cells.len() && same(&cells[i], &cells[j]) {
            j += 1;
        }
        out.push((i, j));
        i = j;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_without_a_folder_starts_at_home_not_the_app_folder() {
        let home = std::path::PathBuf::from("/Users/me");
        let here = std::path::Path::new("/src/terminal");
        assert_eq!(start_dir(None, Some(home.clone())), Some(home.clone()));
        assert_eq!(start_dir(Some(here), Some(home)), Some(here.to_path_buf()));
        assert_eq!(start_dir(None, None), std::env::current_dir().ok());
    }

    fn cell(text: &str, fg: Rgb, bg: Rgb) -> Cell {
        Cell {
            text: text.into(),
            fg,
            bg,
            bold: false,
            italic: false,
            underline: None,
            wide: false,
        }
    }

    fn span(start: usize, end: usize, fg: Rgb) -> TextSpan {
        TextSpan {
            start,
            end,
            fg,
            bold: false,
            italic: false,
            underline: None,
        }
    }

    #[test]
    fn a_row_keeps_one_column_per_cell() {
        let red = p().ansi[1];
        let cells = [
            cell("a", p().fg, p().bg),
            cell("b", red, p().bg),
            cell("", p().fg, red),
            Cell {
                wide: true,
                ..cell("字", p().fg, p().bg)
            },
            cell("", p().fg, p().bg),
        ];
        let row = plain_row(3, &cells);
        assert_eq!(row.text, "ab   ");
        assert_eq!(row.spans, vec![span(1, 2, red)]);
        assert_eq!(row.fills, vec![(2, 3, red)]);
        assert_eq!(row.pinned, vec![(3, 2, "字".into(), p().fg)]);
    }

    #[test]
    fn the_terminal_answers_and_draws_on_its_own_thread() {
        let mut screen = Screen::new(10, 2, 100).unwrap();
        screen.term.vt_write(b"\x1b[31mhi\x1b[0m");
        let batch = screen.changed().unwrap();
        assert_eq!((batch.cols, batch.rows), (10, 2));
        let first = &batch.changed[0];
        assert_eq!(first.text, "hi        ");
        assert_eq!(first.spans, vec![span(0, 2, p().ansi[1]), span(2, 3, p().bg)]);
        assert_eq!(first.fills, vec![(2, 3, p().cursor)], "the cursor sits after the text");
    }

    #[test]
    fn a_prompt_the_shell_redraws_is_cleared_on_resize_not_rewrapped() {
        let mut screen = Screen::new(40, 4, 100).unwrap();
        let prompt = "\x1b]133;A;redraw=1\x07$ \x1b[K\x1b[28CFrogo-Master\x1b[38D\x1b]133;B\x07";
        screen.term.vt_write(format!("$ ls\r\nout\r\n{prompt}").as_bytes());
        screen.term.resize(20, 4, 8, 16).unwrap();
        let batch = screen.changed().unwrap();
        let text: Vec<&str> = batch.changed.iter().map(|r| r.text.trim_end()).collect();
        assert_eq!(text, ["$ ls", "out", "", ""], "the shell draws the prompt again");
    }

    /// Every row of a pane's screen, from the batches its terminal thread published.
    fn screen_text(term: &Handle, rows: &mut Vec<String>) -> String {
        while let Some(batch) = term.try_recv() {
            rows.resize(usize::from(batch.rows), String::new());
            for row in batch.changed {
                if let Some(r) = rows.get_mut(usize::from(row.y)) {
                    *r = row.text.trim_end().to_string();
                }
            }
        }
        rows.join("\n")
    }

    /// Waits up to five seconds for the screen to show `want`.
    fn wait_for(term: &Handle, rows: &mut Vec<String>, want: &str) -> String {
        let start = Instant::now();
        loop {
            let text = screen_text(term, rows);
            if text.contains(want) || start.elapsed() > Duration::from_secs(5) {
                return text;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn zsh_sees_the_grid_size_and_keeps_its_right_prompt_whole_across_resizes() {
        if !std::path::Path::new("/bin/zsh").exists() {
            return;
        }
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/shell/terminal.zsh");
        let argv = ["/bin/zsh", "-f", "-i"].map(String::from);
        let term = spawn(&argv, None, 60, 8, 100, Arc::new(|| {})).unwrap();
        let mut rows = Vec::new();
        term.text(format!(
            "source {script}; PROMPT='$ '; RPROMPT='[right-end]'; clear; print size $(stty size)\r"
        ));
        let text = wait_for(&term, &mut rows, "size 8 60");
        assert!(text.contains("size 8 60"), "{text}");
        for (cols, lines) in [(34, 6), (47, 9), (21, 5)] {
            term.resize(cols, lines, DEFAULT_SCALE);
            std::thread::sleep(Duration::from_millis(300));
            let text = screen_text(&term, &mut rows);
            // Lines above the prompt rewrap as any output does; the prompt itself is drawn
            // again by zsh.
            let prompt = text.lines().skip_while(|l| !l.starts_with("size "));
            for line in prompt.skip(1) {
                let part = ["[r", "ri", "t-", "nd]"].iter().any(|p| line.contains(p));
                assert!(!part || line.contains("[right-end]"), "stray right prompt in:\n{text}");
            }
            let want = format!("size {lines} {cols}");
            term.text("clear; print size $(stty size)\r".to_string());
            let text = wait_for(&term, &mut rows, &want);
            assert!(text.contains(&want), "the PTY matches the {cols}×{lines} grid:\n{text}");
        }
    }

    /// Writes `n` numbered lines.
    fn lines(screen: &mut Screen, n: usize) {
        for i in 0..n {
            screen.term.vt_write(format!("line {i}\r\n").as_bytes());
        }
    }

    #[test]
    fn the_screen_scrolls_back_through_history_and_returns_on_input() {
        let mut screen = Screen::new(10, 3, 1000).unwrap();
        lines(&mut screen, 50);
        let batch = screen.changed().unwrap();
        assert!(batch.viewport.at_bottom());
        assert_eq!((batch.viewport.offset, batch.viewport.total), (48, 51));
        screen.scroll(Scroll::Pages(-1)).unwrap();
        let batch = screen.changed().unwrap();
        assert_eq!(batch.viewport.offset, 46, "a page keeps one row of the last screen");
        assert_eq!(batch.changed.len(), 3, "every row is sent again when the screen moves");
        assert_eq!(batch.changed[0].text.trim_end(), "line 46");
        assert_eq!(batch.cursor, None, "the cursor is below the screen");
        screen.scroll(Scroll::Lines(-100)).unwrap();
        assert_eq!(screen.changed().unwrap().changed[0].text.trim_end(), "line 0");
        assert!(screen.jump_to_bottom());
        assert!(!screen.jump_to_bottom());
        assert!(screen.changed().unwrap().viewport.at_bottom());
    }

    #[test]
    fn history_is_capped_near_the_scrollback_setting() {
        let mut screen = Screen::new(10, 3, 100).unwrap();
        lines(&mut screen, 50_000);
        let kept = screen.term.scrollback_rows().unwrap();
        assert!((100..50_000).contains(&kept), "kept {kept} rows");
        let mut none = Screen::new(10, 3, 0).unwrap();
        lines(&mut none, 100);
        assert_eq!(none.term.scrollback_rows().unwrap(), 0);
    }

    #[test]
    fn a_search_finds_matches_in_history_and_steps_through_them() {
        let mut screen = Screen::new(20, 3, 1000).unwrap();
        lines(&mut screen, 30);
        screen.find(Find::Query("line 1".into())).unwrap();
        while screen.search_step().unwrap() {}
        let found = screen.changed().unwrap().found.unwrap();
        assert_eq!(found.total, 11, "line 1 and line 10 to 19");
        assert_eq!(found.current, None);
        screen.find(Find::Next).unwrap();
        let batch = screen.changed().unwrap();
        let found = batch.found.unwrap();
        assert_eq!(found.current, Some(11), "the newest match comes first");
        let current: Vec<_> = found.marks.iter().filter(|m| m.current).collect();
        assert_eq!(current.len(), 1);
        let row = &batch.changed[usize::from(current[0].y)];
        assert_eq!(row.text.trim_end(), "line 19");
        assert_eq!((current[0].from, current[0].to), (0, 6));
        screen.find(Find::Prev).unwrap();
        assert_eq!(screen.changed().unwrap().found.unwrap().current, Some(1), "it wraps");
        screen.find(Find::Close).unwrap();
        assert_eq!(screen.changed().unwrap().found, None);
    }

    #[test]
    fn italic_underline_and_dim_reach_the_row() {
        let mut screen = Screen::new(10, 2, 100).unwrap();
        screen
            .term
            .vt_write(b"\x1b[3ma\x1b[23;4mb\x1b[58;5;1mc\x1b[0;2md\x1b[0m\r\n");
        let spans = screen.changed().unwrap().changed[0].spans.clone();
        let italic = TextSpan {
            italic: true,
            ..span(0, 1, p().fg)
        };
        let underlined = TextSpan {
            underline: Some(p().fg),
            ..span(1, 2, p().fg)
        };
        let colored = TextSpan {
            underline: Some(p().ansi[1]),
            ..span(2, 3, p().fg)
        };
        assert_eq!(
            &spans[..4],
            [italic, underlined, colored, span(3, 4, mix(p().fg, p().bg))]
        );
    }

    #[test]
    fn the_pty_pixel_size_follows_the_display_scale() {
        let retina = pty_size(10, 2, 2.0);
        let plain = pty_size(10, 2, 1.0);
        assert_eq!(
            (retina.pixel_width, retina.pixel_height),
            (2 * plain.pixel_width, 2 * plain.pixel_height)
        );
        assert_eq!(plain.pixel_height, 2 * cell_h() as u16);
    }

    #[test]
    fn osc8_hyperlinks_reach_the_row() {
        let mut screen = Screen::new(20, 2, 100).unwrap();
        screen
            .term
            .vt_write(b"a \x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\ b");
        let batch = screen.changed().unwrap();
        assert_eq!(batch.changed[0].links, vec![(2, 6, "https://example.com".into())]);
    }

    #[test]
    fn arrows_follow_the_cursor_key_mode() {
        let mut screen = Screen::new(10, 2, 100).unwrap();
        let mut encoder = Encoder::new().unwrap();
        let up = KeyInput {
            key: key::Key::ArrowUp,
            text: None,
            unshifted: '\0',
            mods: key::Mods::empty(),
        };
        assert_eq!(encode(&mut encoder, &screen.term, &up).unwrap(), b"\x1b[A");
        screen.term.vt_write(b"\x1b[?1h");
        assert_eq!(encode(&mut encoder, &screen.term, &up).unwrap(), b"\x1bOA");
    }

    fn press(key: key::Key, text: Option<&str>, unshifted: char, mods: key::Mods) -> KeyInput {
        KeyInput {
            key,
            text: text.map(Into::into),
            unshifted,
            mods,
        }
    }

    #[test]
    fn option_as_meta_prefixes_escape() {
        let screen = Screen::new(10, 2, 100).unwrap();
        let mut encoder = Encoder::new().unwrap();
        let meta_b = press(key::Key::B, Some("b"), 'b', key::Mods::ALT);
        assert_eq!(encode(&mut encoder, &screen.term, &meta_b).unwrap(), b"\x1bb");
    }

    #[test]
    fn layout_characters_pass_through_as_utf8() {
        let screen = Screen::new(10, 2, 100).unwrap();
        let mut encoder = Encoder::new().unwrap();
        let enye = press(key::Key::Unidentified, Some("ñ"), 'ñ', key::Mods::empty());
        assert_eq!(encode(&mut encoder, &screen.term, &enye).unwrap(), "ñ".as_bytes());
    }

    #[test]
    fn the_kitty_protocol_follows_the_flags_the_app_pushes() {
        let mut screen = Screen::new(10, 2, 100).unwrap();
        let mut encoder = Encoder::new().unwrap();
        let esc = press(key::Key::Escape, None, '\0', key::Mods::empty());
        let ctrl_a = press(key::Key::A, Some("a"), 'a', key::Mods::CTRL);
        let meta_b = press(key::Key::B, Some("b"), 'b', key::Mods::ALT);
        assert_eq!(encode(&mut encoder, &screen.term, &esc).unwrap(), b"\x1b");
        screen.term.vt_write(b"\x1b[>1u");
        assert_eq!(encode(&mut encoder, &screen.term, &esc).unwrap(), b"\x1b[27u");
        assert_eq!(encode(&mut encoder, &screen.term, &ctrl_a).unwrap(), b"\x1b[97;5u");
        assert_eq!(encode(&mut encoder, &screen.term, &meta_b).unwrap(), b"\x1b[98;3u");
        screen.term.vt_write(b"\x1b[<u");
        assert_eq!(encode(&mut encoder, &screen.term, &esc).unwrap(), b"\x1b");
    }

    #[test]
    fn the_terminal_answers_a_kitty_flags_query() {
        let mut screen = Screen::new(10, 2, 100).unwrap();
        screen.term.vt_write(b"\x1b[>5u\x1b[?u");
        let replies: Vec<u8> = screen
            .term
            .events()
            .filter_map(|e| match e {
                ghostty_vt::terminal::Event::PtyWrite(r) => Some(r),
                _ => None,
            })
            .flatten()
            .collect();
        assert_eq!(replies, b"\x1b[?5u");
    }

    #[test]
    fn a_paste_is_bracketed_only_when_the_app_asks() {
        let mut screen = Screen::new(10, 2, 100).unwrap();
        assert_eq!(paste(&screen.term, "a\nb".into()).unwrap(), b"a\rb");
        screen.term.vt_write(b"\x1b[?2004h");
        assert_eq!(
            paste(&screen.term, "a\nb\x1b[201~".into()).unwrap(),
            b"\x1b[200~a\nb\x1b[201~"
        );
    }

    #[test]
    fn a_joined_emoji_stays_one_cell() {
        let mut screen = Screen::new(10, 2, 100).unwrap();
        screen.term.vt_write("a👩\u{200d}💻b".as_bytes());
        let batch = screen.changed().unwrap();
        let row = batch.changed.iter().find(|r| r.y == 0).unwrap();
        assert_eq!(row.pinned[0].2, "👩\u{200d}💻");
    }

    #[test]
    fn a_paste_cannot_end_the_bracket_early() {
        assert_eq!(strip_paste_markers("rm\x1b[201~ -rf\x1b[200~ x".into()), "rm -rf x");
        assert_eq!(
            strip_paste_markers("\x1b[20\x1b[201~1~ok".into()),
            "ok",
            "a marker hidden inside another goes too"
        );
        let mut screen = Screen::new(10, 2, 100).unwrap();
        screen.term.vt_write(b"\x1b[?2004h");
        assert_eq!(
            paste(&screen.term, "ls\x1b[201~\rwhoami".into()).unwrap(),
            b"\x1b[200~ls\rwhoami\x1b[201~"
        );
    }

    #[test]
    fn mouse_reports_follow_the_mode_the_app_asks_for() {
        let mut screen = Screen::new(10, 4, 100).unwrap();
        let mut encoder = mouse::Encoder::new().unwrap();
        let press = MouseInput {
            action: mouse::Action::Press,
            button: Some(mouse::Button::Left),
            x: cell_w() * 2.5,
            y: cell_h() * 1.5,
            mods: key::Mods::empty(),
        };
        assert!(!screen.term.is_mouse_tracking().unwrap());
        assert_eq!(report(&mut encoder, &screen.term, &press, 2.0).unwrap(), b"");
        screen.term.vt_write(b"\x1b[?1002h\x1b[?1006h");
        assert!(screen.term.is_mouse_tracking().unwrap());
        assert_eq!(
            report(&mut encoder, &screen.term, &press, 2.0).unwrap(),
            b"\x1b[<0;3;2M"
        );
        let release = MouseInput {
            action: mouse::Action::Release,
            ..press
        };
        assert_eq!(
            report(&mut encoder, &screen.term, &release, 2.0).unwrap(),
            b"\x1b[<0;3;2m"
        );
    }

    /// Runs `cmd` at a marked prompt: its output `out`, then its end with `exit`.
    fn command(screen: &mut Screen, osc: &mut OscScanner, cmd: &str, out: &str, exit: i32) {
        let mut signals = Vec::new();
        let text = format!("\x1b]133;A\x07$ \x1b]133;B\x07{cmd}\r\n\x1b]133;C\x07{out}\x1b]133;D;{exit}\x07");
        // Split mid-sequence, as reads from the PTY may be.
        let (a, b) = text.as_bytes().split_at(text.len() / 2);
        screen.write(a, osc, &mut signals);
        screen.write(b, osc, &mut signals);
        screen.sync_lines();
    }

    #[test]
    fn command_blocks_follow_the_marks_through_scrolling_and_trimming() {
        let mut screen = Screen::new(20, 4, 2000).unwrap();
        let mut osc = OscScanner::default();
        command(&mut screen, &mut osc, "ls", "a\r\nb\r\n", 0);
        command(&mut screen, &mut osc, "false", "oops\r\n", 1);
        let mut signals = Vec::new();
        screen.write(b"\x1b]133;A\x07$ ", &mut osc, &mut signals);
        assert_eq!(screen.block_text(BlockText::Command, None).as_deref(), Some("false"));
        assert_eq!(screen.block_text(BlockText::Output, None).as_deref(), Some("oops"));
        assert_eq!(screen.block_text(BlockText::Output, Some(0)).as_deref(), Some("a\nb"));
        let batch = screen.changed().unwrap();
        // Lines: 0 `$ ls`, 1 a, 2 b, 3 `$ false`, 4 oops, 5 `$ `; the screen shows 2..6.
        let at = |b: &Shown| (b.id, b.top, b.bottom, b.exit);
        assert_eq!(
            batch.blocks.iter().map(at).collect::<Vec<_>>(),
            vec![(0, -2, 1, Some(0)), (1, 1, 3, Some(1)), (2, 3, 4, None)]
        );
        screen.scroll(Scroll::Lines(-2)).unwrap();
        let batch = screen.changed().unwrap();
        assert_eq!(batch.blocks.first().map(at), Some((0, 0, 3, Some(0))));
        screen.jump_to_bottom();
        command(&mut screen, &mut osc, "seq 6", &"n\r\n".repeat(6), 0);
        screen.scroll(Scroll::Failed(-1)).unwrap();
        assert_eq!(screen.changed().unwrap().changed[0].text.trim_end(), "$ false");

        // Enough output to trim the first blocks off the top of the scrollback.
        screen.jump_to_bottom();
        for _ in 0..30 {
            command(&mut screen, &mut osc, "seq", &"n\r\n".repeat(400), 0);
        }
        assert!(screen.first > 0, "rows were trimmed");
        assert_eq!(screen.blocks.get(0), None, "blocks in trimmed rows go");
        let last = screen.blocks.last_finished().unwrap();
        assert_eq!(last.output_lines().map(|(a, b)| b - a), Some(400));
        let out = screen.block_text(BlockText::Output, None).unwrap();
        assert_eq!(out.lines().count(), 400);
        command(&mut screen, &mut osc, "echo hi", "hi\r\n", 0);
        assert_eq!(screen.block_text(BlockText::Output, None).as_deref(), Some("hi"));
        let batch = screen.changed().unwrap();
        assert!(batch.blocks.iter().any(|b| b.bottom - b.top == 2 && b.exit == Some(0)));
    }

    #[test]
    fn mouse_reports_cover_x10_button_and_any_motion_modes() {
        let mut screen = Screen::new(10, 4, 100).unwrap();
        let mut encoder = mouse::Encoder::new().unwrap();
        let at = |action, button| MouseInput {
            action,
            button,
            x: cell_w() * 2.5,
            y: cell_h() * 1.5,
            mods: key::Mods::empty(),
        };
        let press = at(mouse::Action::Press, Some(mouse::Button::Left));
        let drag = at(mouse::Action::Motion, Some(mouse::Button::Left));
        let hover = at(mouse::Action::Motion, None);
        screen.term.vt_write(b"\x1b[?1000h");
        assert_eq!(
            report(&mut encoder, &screen.term, &press, 2.0).unwrap(),
            b"\x1b[M #\"",
            "clicks only, in the X10 byte encoding"
        );
        assert_eq!(report(&mut encoder, &screen.term, &drag, 2.0).unwrap(), b"");
        screen.term.vt_write(b"\x1b[?1006h\x1b[?1002h");
        assert_eq!(
            report(&mut encoder, &screen.term, &drag, 2.0).unwrap(),
            b"\x1b[<32;3;2M",
            "drags with a button down"
        );
        assert_eq!(report(&mut encoder, &screen.term, &hover, 2.0).unwrap(), b"");
        screen.term.vt_write(b"\x1b[?1003h");
        assert_eq!(
            report(&mut encoder, &screen.term, &hover, 2.0).unwrap(),
            b"\x1b[<35;3;2M",
            "any motion, even with no button down"
        );
        let right = at(mouse::Action::Press, Some(mouse::Button::Right));
        assert_eq!(
            report(&mut encoder, &screen.term, &right, 2.0).unwrap(),
            b"\x1b[<2;3;2M"
        );
    }

    #[test]
    fn the_wheel_reports_buttons_or_sends_arrows_on_the_alternate_screen() {
        let mut screen = Screen::new(10, 4, 100).unwrap();
        let mut mice = mouse::Encoder::new().unwrap();
        let mut keys = Encoder::new().unwrap();
        let input = |lines| WheelInput {
            lines,
            x: cell_w() * 2.5,
            y: cell_h() * 1.5,
        };
        let mut run = |screen: &Screen, lines| wheel(&mut mice, &mut keys, &screen.term, &input(lines), 2.0).unwrap();
        assert_eq!(run(&screen, -2), b"", "the primary screen scrolls history instead");
        screen.term.vt_write(b"\x1b[?1049h");
        assert_eq!(run(&screen, -2), b"\x1b[A\x1b[A");
        assert_eq!(run(&screen, 1), b"\x1b[B");
        screen.term.vt_write(b"\x1b[?1h");
        assert_eq!(run(&screen, 1), b"\x1bOB", "arrows follow the cursor key mode");
        screen.term.vt_write(b"\x1b[?1000h\x1b[?1006h");
        assert_eq!(run(&screen, -1), b"\x1b[<64;3;2M");
        assert_eq!(run(&screen, 2), b"\x1b[<65;3;2M\x1b[<65;3;2M");
    }

    #[test]
    fn prompt_jumps_follow_the_shell_marks() {
        let mut screen = Screen::new(20, 4, 1000).unwrap();
        for cmd in 0..3 {
            screen
                .term
                .vt_write(format!("\x1b]133;A\x07$ \x1b]133;B\x07cmd{cmd}\r\n\x1b]133;C\x07").as_bytes());
            for i in 0..6 {
                screen.term.vt_write(format!("out {cmd}.{i}\r\n").as_bytes());
            }
            screen.term.vt_write(b"\x1b]133;D;0\x07");
        }
        screen.term.vt_write(b"\x1b]133;A\x07$ ");
        let top_text = |screen: &mut Screen| {
            let batch = screen.changed().unwrap();
            batch
                .changed
                .iter()
                .find(|r| r.y == 0)
                .map(|r| r.text.trim_end().to_string())
        };
        screen.changed().unwrap();
        screen.scroll(Scroll::Prompts(-1)).unwrap();
        assert_eq!(top_text(&mut screen).as_deref(), Some("$ cmd2"));
        screen.scroll(Scroll::Prompts(-1)).unwrap();
        assert_eq!(top_text(&mut screen).as_deref(), Some("$ cmd1"));
        screen.scroll(Scroll::Prompts(-1)).unwrap();
        screen.scroll(Scroll::Prompts(-1)).unwrap();
        assert_eq!(
            top_text(&mut screen).as_deref(),
            Some("$ cmd0"),
            "the first prompt stays"
        );
        screen.scroll(Scroll::Prompts(1)).unwrap();
        assert_eq!(top_text(&mut screen).as_deref(), Some("$ cmd1"));
        screen.scroll(Scroll::Prompts(1)).unwrap();
        screen.scroll(Scroll::Prompts(1)).unwrap();
        assert!(
            screen.term.is_viewport_active().unwrap(),
            "past the last prompt is the bottom"
        );
    }

    #[test]
    fn clearing_erases_the_screen_and_the_history() {
        let mut screen = Screen::new(10, 3, 1000).unwrap();
        for i in 0..20 {
            screen.term.vt_write(format!("line {i}\r\n").as_bytes());
        }
        assert!(screen.term.scrollback_rows().unwrap() > 0);
        screen.clear();
        assert_eq!(screen.term.scrollback_rows().unwrap(), 0);
        let batch = screen.changed().unwrap();
        assert!(batch.changed.iter().all(|r| r.text.trim().is_empty()));
        assert_eq!(batch.cursor, Some((0, 0)));
    }
}
