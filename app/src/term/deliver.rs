//! Handing text to a coding agent, and to nothing else that may read the same terminal.
//!
//! What is written to a PTY waits in the kernel until some process reads it. When the agent ends
//! before it has, its shell takes the terminal back and reads the rest as typed: lines, and so
//! commands. A check before one big write is not enough, since the write waits for a reader
//! whenever about a kilobyte is unread. So the text goes in pieces that fit, each written only
//! while the agent holds the terminal, and until the last one is read the kernel tells this
//! thread the moment the agent ends, to discard what is left unread.
//!
//! The agent can still end between a check and its write. So that such a piece runs nothing, a
//! line's end is written only once the agent has read all before it, and starts the next piece:
//! the shell can get an empty line and the text of one more, never that line's end.

use std::sync::mpsc::Sender;
use std::time::{Duration, SystemTime};

use crate::process::Process;

/// Text for one run of an agent.
#[derive(Debug)]
pub struct Delivery {
    pub text: String,
    /// The agent's name, one of [`crate::activity::AGENTS`].
    pub agent: String,
    /// The process that led the terminal's foreground when the run was seen.
    pub leader: Process,
    /// When it is too late to begin: whoever asked has given up.
    pub until: SystemTime,
    pub reply: Sender<Sent>,
}

/// What became of a [`Delivery`]. Only [`Sent::Done`] and [`Sent::Partly`] wrote anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    /// The agent held the terminal until all of it was read.
    Done,
    /// The agent ended, or read nothing for [`STALL`], before all of it was read. The unread rest
    /// was discarded.
    Partly,
    /// That run is over.
    Gone,
    /// The run goes on, but no process of this terminal is the agent, as over SSH.
    Unconfirmed,
    /// The agent does not take bracketed pastes now, so lines would arrive as if typed.
    NoPaste,
    /// The session server is from a version that cannot check any of this.
    OldServer,
}

/// How long a delivery may take to begin.
pub const START: Duration = Duration::from_secs(2);
/// How long the agent may leave the text unread.
pub const STALL: Duration = Duration::from_secs(2);
/// How long a whole delivery may take, however well the agent reads.
pub const LONGEST: Duration = Duration::from_secs(15);

#[cfg(target_os = "macos")]
pub(super) use macos::deliver;

#[cfg(not(target_os = "macos"))]
pub(super) fn deliver(
    _: &dyn portable_pty::MasterPty,
    _: &mut dyn std::io::Write,
    _: &[u8],
    _: bool,
    _: Process,
    _: &str,
) -> Sent {
    Sent::Unconfirmed
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::Cell;
    use std::io::{self, Write};
    use std::os::fd::AsRawFd;
    use std::time::Instant;

    use filedescriptor::FileDescriptor;
    use nix::sys::event::{EvFlags, EventFilter, FilterFlag, KEvent, Kqueue};
    use portable_pty::MasterPty;
    use rustix::termios::{LocalModes, QueueSelector, tcflush, tcgetattr};

    use super::*;
    use crate::process::agent_led_by;

    /// The most bytes left unread at a time. A write waits for a reader at 1022.
    const UNREAD: usize = 1000;
    /// The end of a bracketed paste.
    const PASTE_END: &[u8] = b"\x1b[201~";

    /// Writes `paste`, for the agent called `name` whose run `leader` leads, if it is `bracketed`.
    pub(in crate::term) fn deliver(
        master: &dyn MasterPty,
        writer: &mut dyn Write,
        paste: &[u8],
        bracketed: bool,
        leader: Process,
        name: &str,
    ) -> Sent {
        if !leader.alive() || !leads(master, leader) {
            return Sent::Gone;
        }
        let Some(agent) = agent_led_by(leader, name) else {
            return if leader.alive() { Sent::Unconfirmed } else { Sent::Gone };
        };
        let Some(line) = Line::watch(master, leader, agent).ok() else {
            return if leader.alive() { Sent::Unconfirmed } else { Sent::Gone };
        };
        // Looked for again now that its end, or another program in its place, would be told.
        if !line.held() || agent_led_by(leader, name) != Some(agent) {
            return Sent::Gone;
        }
        if !bracketed || !line.raw() {
            return Sent::NoPaste;
        }
        let mut written = 0;
        match line.feed(writer, paste, &mut written) {
            Ok(true) => Sent::Done,
            _ if written == 0 && line.held() => Sent::Unconfirmed,
            _ if written == 0 => Sent::Gone,
            _ => {
                let _ = tcflush(&line.fd, QueueSelector::IFlush);
                // An agent that only fell behind would take what is typed next as more of the
                // paste.
                if line.held() && line.raw() {
                    let _ = writer.write_all(PASTE_END);
                }
                Sent::Partly
            }
        }
    }

    /// Whether the terminal's foreground is `leader`'s group.
    fn leads(master: &dyn MasterPty, leader: Process) -> bool {
        master.process_group_leader().and_then(|p| u32::try_from(p).ok()) == Some(leader.pid)
    }

    /// The PTY while a delivery goes on.
    struct Line<'a> {
        master: &'a dyn MasterPty,
        fd: FileDescriptor,
        leader: Process,
        /// Reports the agent or its leader ending or becoming another program, and the PTY being
        /// read from.
        events: Kqueue,
        /// The agent or its leader ended, or became another program.
        over: Cell<bool>,
        /// The PTY was read from since this was last cleared.
        read: Cell<bool>,
    }

    impl<'a> Line<'a> {
        fn watch(master: &'a dyn MasterPty, leader: Process, agent: Process) -> io::Result<Self> {
            let fd = master.as_raw_fd().ok_or(io::ErrorKind::Unsupported)?;
            let fd = FileDescriptor::dup(&fd).map_err(io::Error::other)?;
            let events = Kqueue::new()?;
            let ends = |p: Process| {
                KEvent::new(
                    p.pid as usize,
                    EventFilter::EVFILT_PROC,
                    EvFlags::EV_ADD,
                    FilterFlag::NOTE_EXIT | FilterFlag::NOTE_EXEC,
                    0,
                    0,
                )
            };
            let read = KEvent::new(
                fd.as_raw_fd() as usize,
                EventFilter::EVFILT_WRITE,
                EvFlags::EV_ADD | EvFlags::EV_CLEAR,
                FilterFlag::empty(),
                0,
                0,
            );
            events.kevent(
                &[ends(leader), ends(agent), read],
                &mut [],
                Some(timespec(Duration::ZERO)),
            )?;
            Ok(Line {
                master,
                fd,
                leader,
                events,
                over: Cell::new(false),
                read: Cell::new(false),
            })
        }

        /// Takes what the kernel reports, sleeping up to `wait` for it.
        fn wait(&self, wait: Duration) {
            let none = KEvent::new(0, EventFilter::EVFILT_USER, EvFlags::empty(), FilterFlag::empty(), 0, 0);
            let mut out = [none; 3];
            match self.events.kevent(&[], &mut out, Some(timespec(wait))) {
                Ok(n) => {
                    for event in &out[..n] {
                        match event.filter() {
                            Ok(EventFilter::EVFILT_WRITE) => self.read.set(true),
                            _ => self.over.set(true),
                        }
                    }
                }
                Err(nix::errno::Errno::EINTR) => {}
                Err(_) => self.over.set(true),
            }
        }

        /// Whether the agent still runs and holds the terminal.
        fn held(&self) -> bool {
            self.wait(Duration::ZERO);
            !self.over.get() && leads(self.master, self.leader)
        }

        /// Whether the terminal passes keys on as they come, as every full-screen agent has it.
        /// One about to leave turns this off first, and line by line is how a shell reads too.
        fn raw(&self) -> bool {
            tcgetattr(&self.fd).is_ok_and(|t| !t.local_modes.contains(LocalModes::ICANON))
        }

        /// Writes `paste` as the agent reads it, counting in `written`; true once all of it was
        /// read with the agent there to the end.
        fn feed(&self, writer: &mut dyn Write, paste: &[u8], written: &mut usize) -> io::Result<bool> {
            let start = Instant::now();
            let (mut moved, mut before) = (start, usize::MAX);
            loop {
                self.read.set(false);
                let unread = rustix::io::ioctl_fionread(&self.fd)? as usize;
                // Only now: an agent there after the last byte was read is the one that read it.
                if !self.held() {
                    return Ok(false);
                }
                let rest = &paste[*written..];
                if rest.is_empty() && unread == 0 {
                    return Ok(true);
                }
                if unread < before {
                    moved = Instant::now();
                }
                let piece = piece(rest, unread);
                if !piece.is_empty() && self.raw() {
                    *written += piece.len();
                    writer.write_all(piece)?;
                    before = unread + piece.len();
                    continue;
                }
                before = unread;
                let left = STALL
                    .saturating_sub(moved.elapsed())
                    .min(LONGEST.saturating_sub(start.elapsed()));
                if left.is_zero() || !self.raw() {
                    return Ok(false);
                }
                // A read reported since `unread` was counted is not waited for again.
                if !self.read.get() {
                    self.wait(left);
                }
            }
        }
    }

    /// The next bytes of `rest` to write with `unread` bytes waiting: up to the end of the line,
    /// which itself only comes first, and after everything before it was read.
    pub(super) fn piece(rest: &[u8], unread: usize) -> &[u8] {
        let ends = |b: &u8| matches!(b, b'\n' | b'\r');
        let first = usize::from(rest.first().is_some_and(ends));
        if first == 1 && unread > 0 {
            return &[];
        }
        let line = rest[first..].iter().position(ends).map_or(rest.len(), |n| first + n);
        &rest[..line.min(UNREAD.saturating_sub(unread))]
    }

    fn timespec(d: Duration) -> nix::libc::timespec {
        nix::libc::timespec {
            tv_sec: d.as_secs() as _,
            tv_nsec: d.subsec_nanos().into(),
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
pub(crate) mod tests;
