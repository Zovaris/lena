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
use ghostty_vt::render::{CellIterator, RowIterator};
use ghostty_vt::screen::CellWide;
use ghostty_vt::style::{Palette, RgbColor, StyleColor, Underline};
use ghostty_vt::terminal::{Mode, Point, PointCoordinate};
use ghostty_vt::{RenderState, Terminal, TerminalOptions};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use rune::Waker;

use crate::theme::{ANSI, BG, CELL_H, CELL_W, CURSOR, FG, Rgb};

/// Pixels per point assumed for the PTY's pixel size until the UI reports the display's.
pub const DEFAULT_SCALE: f32 = 2.0;

/// The longest the thread parses queued output before it publishes a batch.
const PARSE_BUDGET: Duration = Duration::from_millis(4);

/// One screen row as the UI draws it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlainRow {
    pub y: u16,
    pub text: String,
    /// Byte ranges of `text` drawn other than in the default color and plain style.
    pub spans: Vec<TextSpan>,
    /// Column ranges with a background other than the default.
    pub fills: Vec<(u16, u16, Rgb)>,
    /// Wide or multi-codepoint cells drawn on their own: column, text, color.
    pub pinned: Vec<(u16, String, Rgb)>,
    /// Column ranges of OSC 8 hyperlinks and their URIs.
    pub links: Vec<(u16, u16, String)>,
}

/// A byte range of a row's text with its color and attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
pub struct Batch {
    pub cols: u16,
    pub rows: u16,
    pub changed: Vec<PlainRow>,
    /// Cursor column and row, when it is visible.
    pub cursor: Option<(u16, u16)>,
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
    pub x: f32,
    pub y: f32,
    pub mods: key::Mods,
}

enum ToVt {
    /// Columns, rows and the display's pixels per point.
    Resize(u16, u16, f32),
    Key(KeyInput),
    Text(String),
    Paste(String),
    Mouse(MouseInput),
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
    /// The shell's process id.
    pub pid: Option<u32>,
}

impl Handle {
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

    /// Whether the app on the screen asked for mouse reports, so a drag goes to it rather than
    /// selecting.
    pub fn mouse_tracking(&self) -> bool {
        self.mouse_tracking.load(Ordering::Acquire)
    }

    /// Whether the PTY has produced output and then been quiet for `quiet`, counting a key as
    /// output since its echo is on the way.
    pub fn is_quiet(&self, quiet: Duration) -> bool {
        self.last_output.lock().unwrap().is_some_and(|t| t.elapsed() >= quiet)
    }
}

/// Starts `argv` (the login shell when empty) in `cwd` (the app's own when `None`) on a PTY of
/// `cols` × `rows` and the terminal thread that feeds it. `wake` is called whenever a batch is
/// ready. Dropping the handle ends the terminal thread and kills the child.
pub fn spawn(
    argv: &[String],
    cwd: Option<&std::path::Path>,
    cols: u16,
    rows: u16,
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
        None => CommandBuilder::new_default_prog(),
    };
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    if let Some(dir) = cwd
        .map(std::path::Path::to_path_buf)
        .or_else(|| std::env::current_dir().ok())
    {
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
    let handle = Handle {
        batches,
        control,
        ready: ready.clone(),
        exited: exited.clone(),
        last_output: last_output.clone(),
        mouse_tracking: mouse_tracking.clone(),
        pid: child.process_id(),
    };

    let master = pty.master;
    let mut reader = master.try_clone_reader().map_err(std::io::Error::other)?;
    let (bytes_tx, bytes_rx) = channel::<Vec<u8>>();
    std::thread::Builder::new().name("pty-reader".into()).spawn(move || {
        let mut buf = vec![0; 1 << 16];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 || bytes_tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    })?;
    std::thread::Builder::new().name("terminal".into()).spawn(move || {
        let shared = Shared {
            batches: batch_tx,
            ready,
            wake: wake.clone(),
            last_output,
            mouse_tracking,
        };
        if let Err(e) = run(master, cols, rows, &bytes_rx, &control_rx, &shared) {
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
    ((CELL_W * scale).round() as u32, (CELL_H * scale).round() as u32)
}

struct Shared {
    batches: Sender<Batch>,
    ready: Arc<AtomicBool>,
    wake: Waker,
    last_output: Arc<Mutex<Option<Instant>>>,
    mouse_tracking: Arc<AtomicBool>,
}

fn run(
    master: Box<dyn MasterPty + Send>,
    cols: u16,
    rows: u16,
    bytes: &Receiver<Vec<u8>>,
    control: &Receiver<ToVt>,
    shared: &Shared,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut writer = master.take_writer()?;
    let mut screen = Screen::new(cols, rows)?;
    let mut encoder = Encoder::new()?;
    let mut mice = mouse::Encoder::new()?;
    let mut scale = DEFAULT_SCALE;
    let mut dirty = true;
    let mut eof = false;
    while !eof {
        match bytes.recv_timeout(PARSE_BUDGET) {
            Ok(b) => {
                screen.term.vt_write(&b);
                let start = Instant::now();
                while start.elapsed() < PARSE_BUDGET {
                    match bytes.try_recv() {
                        Ok(b) => screen.term.vt_write(&b),
                        Err(_) => break,
                    }
                }
                *shared.last_output.lock().unwrap() = Some(Instant::now());
                let tracking = screen.term.is_mouse_tracking().unwrap_or(false);
                shared.mouse_tracking.store(tracking, Ordering::Release);
                dirty = true;
            }
            Err(RecvTimeoutError::Disconnected) => eof = true,
            Err(RecvTimeoutError::Timeout) => {}
        }
        for event in screen.term.events() {
            if let ghostty_vt::terminal::Event::PtyWrite(reply) = event {
                writer.write_all(&reply)?;
            }
        }
        loop {
            let msg = match control.try_recv() {
                Ok(msg) => msg,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            };
            match msg {
                ToVt::Resize(c, r, s) => {
                    scale = s;
                    let (cell_w, cell_h) = cell_px(scale);
                    screen.term.resize(c, r, cell_w, cell_h)?;
                    master.resize(pty_size(c, r, scale))?;
                    dirty = true;
                }
                ToVt::Key(input) => {
                    let out = encode(&mut encoder, &screen.term, &input)?;
                    writer.write_all(&out)?;
                }
                ToVt::Text(text) => writer.write_all(text.as_bytes())?,
                ToVt::Paste(text) => writer.write_all(&paste(&screen.term, text)?)?,
                ToVt::Mouse(input) => writer.write_all(&report(&mut mice, &screen.term, &input, scale)?)?,
            }
        }
        writer.flush()?;
        if (dirty || eof) && shared.ready.swap(false, Ordering::AcqRel) {
            let batch = screen.changed()?;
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

/// `text` as the app expects a paste: control bytes blanked, and wrapped in bracketed-paste
/// markers when the app turned them on, otherwise with newlines sent as returns.
fn paste(term: &Terminal, text: String) -> ghostty_vt::error::Result<Vec<u8>> {
    let bracketed = term.mode(Mode::BRACKETED_PASTE)?;
    let mut data = text.into_bytes();
    let mut out = vec![0; data.len() + 16];
    let n = ghostty_vt::paste::encode(&mut data, bracketed, &mut out)?;
    out.truncate(n);
    Ok(out)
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
    let button = (input.action != mouse::Action::Motion).then_some(mouse::Button::Left);
    event
        .set_action(input.action)
        .set_button(button)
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
        .set_any_button_pressed(input.action == mouse::Action::Motion)
        .encode_to_vec(&event, &mut out)?;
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
}

impl Screen {
    fn new(cols: u16, rows: u16) -> ghostty_vt::error::Result<Self> {
        let mut term = Terminal::new(TerminalOptions {
            cols,
            rows,
            ..Default::default()
        })?;
        term.set_default_fg_color(Some(rgb(FG)))?;
        term.set_default_bg_color(Some(rgb(BG)))?;
        term.set_default_cursor_color(Some(rgb(CURSOR)))?;
        let mut palette = term.default_color_palette()?;
        for (slot, c) in palette.0.iter_mut().zip(ANSI) {
            *slot = rgb(c);
        }
        term.set_default_color_palette(Some(Palette(palette.0)))?;
        Ok(Self {
            term,
            render: RenderState::new()?,
            rows: RowIterator::new()?,
            cells: CellIterator::new()?,
            cursor_row: None,
        })
    }

    /// Rows that changed since the last call, the cursor drawn as an inverted cell.
    fn changed(&mut self) -> ghostty_vt::error::Result<Batch> {
        let cols = self.term.cols()?;
        let rows = self.term.rows()?;
        let cursor = if self.term.is_cursor_visible()? {
            Some((self.term.cursor_x()?, self.term.cursor_y()?))
        } else {
            None
        };
        let previous = std::mem::replace(&mut self.cursor_row, cursor.map(|c| c.1));
        let snap = self.render.update(&self.term)?;
        let mut it = self.rows.update(&snap)?;
        let mut changed = Vec::new();
        let mut cells: Vec<Cell> = Vec::with_capacity(usize::from(cols));
        let mut y = 0u16;
        while let Some(row) = it.next() {
            let has_cursor = cursor.is_some_and(|c| c.1 == y);
            if row.dirty().unwrap_or(true) || has_cursor || previous == Some(y) {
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
                    c.bg = CURSOR;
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
        })
    }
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
    let mut fg = cell.fg_color()?.map_or(FG, to);
    let mut bg = cell.bg_color()?.map_or(BG, to);
    if style.inverse {
        std::mem::swap(&mut fg, &mut bg);
    }
    if style.faint {
        fg = mix(fg, bg);
    }
    let underline = (style.underline != Underline::None).then(|| match style.underline_color {
        StyleColor::Rgb(c) => to(c),
        StyleColor::Palette(i) => ANSI.get(usize::from(i.0)).copied().unwrap_or(fg),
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
            pinned.push((x as u16, c.text.clone(), c.fg));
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
        if c.fg != FG || c.bold || c.italic || c.underline.is_some() {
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
        if cells[i].bg != BG {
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
        let red = ANSI[1];
        let cells = [
            cell("a", FG, BG),
            cell("b", red, BG),
            cell("", FG, red),
            Cell {
                wide: true,
                ..cell("字", FG, BG)
            },
            cell("", FG, BG),
        ];
        let row = plain_row(3, &cells);
        assert_eq!(row.text, "ab   ");
        assert_eq!(row.spans, vec![span(1, 2, red)]);
        assert_eq!(row.fills, vec![(2, 3, red)]);
        assert_eq!(row.pinned, vec![(3, "字".into(), FG)]);
    }

    #[test]
    fn the_terminal_answers_and_draws_on_its_own_thread() {
        let mut screen = Screen::new(10, 2).unwrap();
        screen.term.vt_write(b"\x1b[31mhi\x1b[0m");
        let batch = screen.changed().unwrap();
        assert_eq!((batch.cols, batch.rows), (10, 2));
        let first = &batch.changed[0];
        assert_eq!(first.text, "hi        ");
        assert_eq!(first.spans, vec![span(0, 2, ANSI[1]), span(2, 3, BG)]);
        assert_eq!(first.fills, vec![(2, 3, CURSOR)], "the cursor sits after the text");
    }

    #[test]
    fn italic_underline_and_dim_reach_the_row() {
        let mut screen = Screen::new(10, 2).unwrap();
        screen
            .term
            .vt_write(b"\x1b[3ma\x1b[23;4mb\x1b[58;5;1mc\x1b[0;2md\x1b[0m\r\n");
        let spans = screen.changed().unwrap().changed[0].spans.clone();
        let italic = TextSpan {
            italic: true,
            ..span(0, 1, FG)
        };
        let underlined = TextSpan {
            underline: Some(FG),
            ..span(1, 2, FG)
        };
        let colored = TextSpan {
            underline: Some(ANSI[1]),
            ..span(2, 3, FG)
        };
        assert_eq!(&spans[..4], [italic, underlined, colored, span(3, 4, mix(FG, BG))]);
    }

    #[test]
    fn the_pty_pixel_size_follows_the_display_scale() {
        let retina = pty_size(10, 2, 2.0);
        let plain = pty_size(10, 2, 1.0);
        assert_eq!(
            (retina.pixel_width, retina.pixel_height),
            (2 * plain.pixel_width, 2 * plain.pixel_height)
        );
        assert_eq!(plain.pixel_height, 2 * CELL_H as u16);
    }

    #[test]
    fn osc8_hyperlinks_reach_the_row() {
        let mut screen = Screen::new(20, 2).unwrap();
        screen
            .term
            .vt_write(b"a \x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\ b");
        let batch = screen.changed().unwrap();
        assert_eq!(batch.changed[0].links, vec![(2, 6, "https://example.com".into())]);
    }

    #[test]
    fn arrows_follow_the_cursor_key_mode() {
        let mut screen = Screen::new(10, 2).unwrap();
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
        let screen = Screen::new(10, 2).unwrap();
        let mut encoder = Encoder::new().unwrap();
        let meta_b = press(key::Key::B, Some("b"), 'b', key::Mods::ALT);
        assert_eq!(encode(&mut encoder, &screen.term, &meta_b).unwrap(), b"\x1bb");
    }

    #[test]
    fn layout_characters_pass_through_as_utf8() {
        let screen = Screen::new(10, 2).unwrap();
        let mut encoder = Encoder::new().unwrap();
        let enye = press(key::Key::Unidentified, Some("ñ"), 'ñ', key::Mods::empty());
        assert_eq!(encode(&mut encoder, &screen.term, &enye).unwrap(), "ñ".as_bytes());
    }

    #[test]
    fn the_kitty_protocol_follows_the_flags_the_app_pushes() {
        let mut screen = Screen::new(10, 2).unwrap();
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
        let mut screen = Screen::new(10, 2).unwrap();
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
        let mut screen = Screen::new(10, 2).unwrap();
        assert_eq!(paste(&screen.term, "a\nb".into()).unwrap(), b"a\rb");
        screen.term.vt_write(b"\x1b[?2004h");
        assert_eq!(
            paste(&screen.term, "a\nb\x1b[201~".into()).unwrap(),
            b"\x1b[200~a\nb [201~\x1b[201~"
        );
    }

    #[test]
    fn mouse_reports_follow_the_mode_the_app_asks_for() {
        let mut screen = Screen::new(10, 4).unwrap();
        let mut encoder = mouse::Encoder::new().unwrap();
        let press = MouseInput {
            action: mouse::Action::Press,
            x: CELL_W * 2.5,
            y: CELL_H * 1.5,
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
}
