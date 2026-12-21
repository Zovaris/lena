//! What the status bar and tab titles show, sampled on a background thread so the UI never
//! waits on `ps`, `lsof` or `git`: each shell's folder, foreground program, SSH host and git
//! state, and the machine's CPU, memory, battery, clock and IP addresses.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use rune::Waker;

use crate::process::Process;

mod command;
mod date;
mod docker;
mod git;
mod network;
mod sampler;
mod system;
#[cfg(test)]
mod tests;

pub use command::{label, short_command};
pub(crate) use date::short_date;
pub use git::Git;
pub use network::Network;
#[cfg(any(test, feature = "tooling"))]
pub use system::Memory;
pub use system::{Battery, System};

use command::*;
use docker::*;
use git::*;
use network::*;
use sampler::*;
use system::*;

/// How often the probe samples when nothing asks for a fresh report. A sample reads the CPU,
/// the clock and each shell's folder and program in process, without starting any program.
const PERIOD: Duration = Duration::from_secs(2);

/// How often the readings that need a program (`vm_stat`, `pmset`, `docker`, `ifconfig`,
/// `tailscale`) and the disk are taken again.
const SLOW: Duration = Duration::from_secs(10);

/// How often the startup disk's free space is read again: it changes slowly, and the read asks
/// the system for purgeable space, the probe's most costly reading.
const DISK: Duration = Duration::from_secs(60);

/// How often the IP addresses are read again when the system reports no network change, for a
/// change it misses (a VPN that comes up without moving the default route).
const ADDRESSES: Duration = Duration::from_secs(60);

/// How long a folder's git state is kept while its shell stays there running the same program,
/// when its work tree can't be watched.
const GIT_FOR: Duration = Duration::from_secs(10);

/// How long a watched work tree's git state is kept when nothing in it changes, in case the
/// system drops an event.
const GIT_WATCHED_FOR: Duration = Duration::from_secs(60);

/// How long a watched work tree's git state is kept after a file outside `.git` changed, so a
/// build writing many files reads it at most this often.
const GIT_EDITED_FOR: Duration = Duration::from_secs(5);

/// How much longer every period is while the window is on screen but another app has focus.
const UNFOCUSED: u32 = 3;

/// How the window is seen, which sets how much the probe does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// On screen and focused: everything at its period.
    Active,
    /// On screen behind another app: everything [`UNFOCUSED`] times less often.
    Unfocused,
    /// Minimised, hidden or covered whole: only each shell's folder and foreground program, so
    /// a command that ends still notifies; nothing that starts a program, and the status bar is
    /// left as it was until the window shows again.
    Hidden,
}

impl Mode {
    /// How many times longer than usual each period is.
    fn stretch(self) -> u32 {
        match self {
            Mode::Active | Mode::Hidden => 1,
            Mode::Unfocused => UNFOCUSED,
        }
    }
}

/// What the window tells the sampling thread.
enum Msg {
    /// The shells to sample from now on.
    Watch(Vec<u32>),
    Mode(Mode),
    /// Whether to read the network rate.
    Rate(bool),
    /// The network changed: read the addresses again.
    Network,
}

/// Where one shell is and what it runs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    pub cwd: Option<PathBuf>,
    /// The foreground program when it isn't the shell itself.
    pub program: Option<String>,
    /// The foreground program's whole command line, when it isn't the shell itself.
    pub command: Option<String>,
    /// The foreground program's process, when it isn't the shell itself.
    pub process: Option<Process>,
    /// The host the foreground `ssh` connects to.
    pub ssh: Option<String>,
    pub git: Option<Git>,
}

/// One sample: the machine, and each shell by process id.
#[derive(Clone, PartialEq, Eq)]
pub struct Report {
    pub system: System,
    pub places: BTreeMap<u32, Place>,
}

/// The UI side of the sampling thread.
pub struct Probe {
    msgs: Sender<Msg>,
    reports: Receiver<Report>,
    mode: std::cell::Cell<Mode>,
    /// Whether the network rate was last asked for.
    rate: std::cell::Cell<bool>,
}

impl Probe {
    /// Starts sampling; `wake` is called whenever a report is ready.
    pub fn start(wake: Waker) -> std::io::Result<Self> {
        let (msgs, msgs_rx) = channel::<Msg>();
        let (reports_tx, reports) = channel();
        std::thread::Builder::new().name("probe".into()).spawn(move || {
            let mut pids = Vec::new();
            let mut mode = Mode::Active;
            let mut rate = false;
            let mut sampler = Sampler::default();
            let mut last: Option<Report> = None;
            loop {
                let mut next = match msgs_rx.recv_timeout(PERIOD * mode.stretch()) {
                    Ok(msg) => Some(msg),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                while let Some(msg) = next.take().or_else(|| msgs_rx.try_recv().ok()) {
                    match msg {
                        Msg::Watch(next) => pids = next,
                        Msg::Mode(next) => {
                            // Coming back on screen reads everything again at once.
                            if mode == Mode::Hidden && next != Mode::Hidden {
                                sampler.stale();
                            }
                            mode = next;
                        }
                        Msg::Rate(on) => rate = on,
                        Msg::Network => sampler.network = None,
                    }
                }
                let report = sampler.sample(&pids, mode, rate, last.as_ref());
                // An unchanged report would only wake the window to draw the same bar again.
                if last.as_ref() == Some(&report) {
                    continue;
                }
                if reports_tx.send(report.clone()).is_err() {
                    return;
                }
                last = Some(report);
                wake();
            }
        })?;
        Ok(Probe {
            msgs,
            reports,
            mode: std::cell::Cell::new(Mode::Active),
            rate: std::cell::Cell::new(false),
        })
    }

    /// Samples these shells from now on, starting with a report right away.
    pub fn watch(&self, pids: Vec<u32>) {
        let _ = self.msgs.send(Msg::Watch(pids));
    }

    /// Reads the IP addresses again right away, after the system reported a network change.
    pub fn network_changed(&self) {
        let _ = self.msgs.send(Msg::Network);
    }

    /// Reads the network rate only while `on`, when the status bar shows it.
    pub fn want_rate(&self, on: bool) {
        if self.rate.replace(on) != on {
            let _ = self.msgs.send(Msg::Rate(on));
        }
    }

    /// Samples as much as a window seen this way needs; a change takes a sample right away.
    pub fn set_mode(&self, mode: Mode) {
        if self.mode.replace(mode) != mode {
            let _ = self.msgs.send(Msg::Mode(mode));
        }
    }

    /// The latest report, if a new one arrived.
    pub fn latest(&self) -> Option<Report> {
        self.reports.try_iter().last()
    }
}

fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The program in the foreground of `shell`'s terminal right now, read from the kernel, for when
/// the last report may be too old; `None` while that is the shell itself.
pub fn foreground_program(shell: u32) -> Option<String> {
    let group = foreground(&[shell]).remove(&shell).filter(|group| *group != shell)?;
    let group = i32::try_from(group).ok().filter(|g| *g > 0)?;
    Some(process_name(group).unwrap_or_else(|| crate::t!("notify.title.command").into()))
}

#[cfg(target_os = "macos")]
fn process_name(pid: i32) -> Option<String> {
    libproc::proc_pid::name(pid).ok().filter(|n| !n.is_empty())
}

#[cfg(not(target_os = "macos"))]
fn process_name(_: i32) -> Option<String> {
    None
}

/// Each shell's foreground process group, read from the kernel.
#[cfg(target_os = "macos")]
fn foreground(shells: &[u32]) -> BTreeMap<u32, u32> {
    use libproc::bsd_info::BSDInfo;
    use libproc::proc_pid::pidinfo;
    shells
        .iter()
        .filter_map(|pid| {
            let info = pidinfo::<BSDInfo>(i32::try_from(*pid).ok()?, 0).ok()?;
            (info.e_tpgid != 0).then_some((*pid, info.e_tpgid))
        })
        .collect()
}

/// Each shell's foreground process group: unknown off macOS.
#[cfg(not(target_os = "macos"))]
fn foreground(_: &[u32]) -> BTreeMap<u32, u32> {
    BTreeMap::new()
}
