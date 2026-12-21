//! The terminal thread's loop: it parses PTY output, answers the UI's requests and publishes a
//! batch of changed rows at most once per frame.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ghostty_vt::key::Encoder;
use ghostty_vt::mouse;
use ghostty_vt::screen::Screen as Buffer;
use ghostty_vt::terminal::Mode;
use portable_pty::MasterPty;
use rune::Waker;

use super::deliver::{Sent, deliver};
use super::encode::{encode, paste, report, wheel};
use super::pty::{DEFAULT_SCALE, cell_px, pty_size};
use super::resize::Resizes;
use super::screen::Screen;
use super::types::{Batch, ToVt};
use crate::activity::{OscScanner, Signal};
use crate::lock::LockExt;

/// The longest the thread parses queued output before it publishes a batch.
const PARSE_BUDGET: Duration = Duration::from_millis(4);

pub(super) struct Shared {
    pub(super) batches: Sender<Batch>,
    pub(super) ready: Arc<AtomicBool>,
    pub(super) wake: Waker,
    pub(super) last_output: Arc<Mutex<Option<Instant>>>,
    pub(super) mouse_tracking: Arc<AtomicBool>,
    pub(super) scrollable: Arc<AtomicBool>,
}

pub(super) fn run(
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
    let mut resizes = Resizes::new((cols, rows, scale));
    while !eof {
        let mut output = false;
        // With nothing left to publish the thread sleeps until a message comes; while a batch
        // waits for the UI to take the last one, or a search is still running, it looks again
        // every parse budget. A resize held back until a drag settles wakes it when it is due.
        let wait = match (dirty, resizes.wait(Instant::now())) {
            (true, Some(w)) => Some(w.min(PARSE_BUDGET)),
            (true, None) => Some(PARSE_BUDGET),
            (false, w) => w,
        };
        let mut next = if let Some(wait) = wait {
            match control.recv_timeout(wait) {
                Ok(msg) => Some(msg),
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
                Err(RecvTimeoutError::Timeout) => None,
            }
        } else {
            match control.recv() {
                Ok(msg) => Some(msg),
                Err(_) => return Ok(()),
            }
        };
        let start = Instant::now();
        while let Some(msg) = next.take() {
            match msg {
                ToVt::Output(b) => {
                    screen.write(&b, &mut osc, &mut signals);
                    output = true;
                }
                ToVt::Eof => eof = true,
                ToVt::Resize(c, r, s) => resizes.request((c, r, s), Instant::now()),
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
                ToVt::Deliver(to) => {
                    dirty |= screen.jump_to_bottom();
                    let sent = if std::time::SystemTime::now() > to.until {
                        Sent::Unconfirmed
                    } else {
                        let bracketed = screen.term.mode(Mode::BRACKETED_PASTE)?;
                        let paste = paste(&screen.term, to.text)?;
                        deliver(&*master, &mut writer, &paste, bracketed, to.leader, &to.agent)
                    };
                    let _ = to.reply.send(sent);
                    // The answer is not part of any batch.
                    (shared.wake)();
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
        if let Some((c, r, s)) = resizes.due(Instant::now()) {
            scale = s;
            let (cell_w, cell_h) = cell_px(scale);
            screen.term.resize(c, r, cell_w, cell_h)?;
            master.resize(pty_size(c, r, scale))?;
            dirty = true;
        }
        if output {
            *shared.last_output.lock_or_recover() = Some(Instant::now());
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
