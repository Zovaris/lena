//! The UI side of a terminal, local or in the session server.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::lock::LockExt;
use crate::process::Process;

use super::deliver::{Delivery, START, Sent};
use super::types::{Batch, BlockText, Find, KeyInput, MouseInput, Scroll, ToVt, WheelInput};

/// The UI side of a running terminal.
pub struct Handle {
    pub(super) batches: Receiver<Batch>,
    pub(super) control: Sender<ToVt>,
    /// Set by the UI once it has taken the last batch, so the thread publishes at most one
    /// batch per frame.
    pub(super) ready: Arc<AtomicBool>,
    /// Set when the child exits and its last output is published.
    pub exited: Arc<AtomicBool>,
    /// When the PTY last produced output.
    pub(super) last_output: Arc<Mutex<Option<Instant>>>,
    /// Whether the app on the screen asked for mouse reports.
    pub(super) mouse_tracking: Arc<AtomicBool>,
    /// Whether the screen scrolls through history: the primary screen without mouse reports.
    pub(super) scrollable: Arc<AtomicBool>,
    /// The shell's process id.
    pub pid: Option<u32>,
    /// The session this handle is attached to, when the terminal runs in the session server.
    pub session: Option<u64>,
    /// Set by [`Handle::detach`]: dropping the handle then leaves a server session running.
    pub(super) detached: Arc<AtomicBool>,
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

    /// A handle on no terminal, and what is sent to it.
    #[cfg(test)]
    pub(crate) fn recorded() -> (Self, Receiver<ToVt>) {
        let (control, sent) = channel();
        let handle = Handle::from_parts(Parts {
            batches: channel().1,
            control,
            exited: Arc::default(),
            last_output: Arc::default(),
            mouse_tracking: Arc::default(),
            scrollable: Arc::default(),
            pid: None,
            session: 0,
        });
        (handle, sent)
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
        *self.last_output.lock_or_recover() = Some(Instant::now());
        let _ = self.control.send(ToVt::Key(input));
    }

    /// Sends text an input method composed (a dead key's accent, a CJK conversion) as typed.
    pub fn text(&self, text: String) {
        *self.last_output.lock_or_recover() = Some(Instant::now());
        let _ = self.control.send(ToVt::Text(text));
    }

    /// Sends `text` as a paste, bracketed when the app asked for it.
    pub fn paste(&self, text: String) {
        *self.last_output.lock_or_recover() = Some(Instant::now());
        let _ = self.control.send(ToVt::Paste(text));
    }

    /// Pastes `text` into the run of `agent` that `leader` leads, only while it holds the
    /// terminal. What became of it comes on the channel, and the UI is woken for it; the channel
    /// closes with no answer when the terminal ended first.
    pub fn deliver(&self, text: String, agent: String, leader: Process) -> Receiver<Sent> {
        *self.last_output.lock_or_recover() = Some(Instant::now());
        let (reply, sent) = channel();
        let _ = self.control.send(ToVt::Deliver(Delivery {
            text,
            agent,
            leader,
            until: std::time::SystemTime::now() + START,
            reply,
        }));
        sent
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
        *self.last_output.lock_or_recover() = Some(Instant::now());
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
        *self.last_output.lock_or_recover() = Some(Instant::now());
        let _ = self.control.send(ToVt::Rerun(id));
    }

    pub fn scrollable(&self) -> bool {
        self.scrollable.load(Ordering::Acquire)
    }

    /// When the PTY last produced output, counting a key as output.
    pub fn last_output(&self) -> Option<Instant> {
        *self.last_output.lock_or_recover()
    }

    /// Whether the PTY has produced output and then been quiet for `quiet`, counting a key as
    /// output since its echo is on the way.
    pub fn is_quiet(&self, quiet: Duration) -> bool {
        self.last_output.lock_or_recover().is_some_and(|t| t.elapsed() >= quiet)
    }
}
