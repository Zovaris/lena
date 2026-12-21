//! Processes told apart for certain, and which one in a terminal's foreground is the agent. A
//! process id alone is not enough: the system gives it to another process later.

/// One process: its id and when it started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    /// Microseconds since 1970.
    pub started: u64,
}

impl Process {
    /// The process `pid` is now; `None` when there is none, or it ended and only waits for its
    /// parent to notice.
    #[cfg(target_os = "macos")]
    pub fn of(pid: u32) -> Option<Self> {
        use libproc::bsd_info::BSDInfo;
        /// `SZOMB` in `sys/proc.h`.
        const ZOMBIE: u32 = 5;
        let info = libproc::proc_pid::pidinfo::<BSDInfo>(i32::try_from(pid).ok()?, 0).ok()?;
        (info.pbi_status != ZOMBIE).then_some(Process {
            pid,
            started: info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
        })
    }

    #[cfg(not(target_os = "macos"))]
    pub fn of(_: u32) -> Option<Self> {
        None
    }

    /// Whether this very process still runs.
    pub fn alive(self) -> bool {
        Process::of(self.pid) == Some(self)
    }
}

/// The process that is agent `name` in the group `leader` leads: the leader itself, or one a
/// wrapper started in its group (`caffeinate claude`). A program that only names an agent in its
/// arguments (`ssh pi`, `tmux attach -t claude`, `vim claude`) is not one, so an agent on another
/// machine or in a terminal multiplexer is not found: it is not a process of this terminal.
#[cfg(target_os = "macos")]
pub fn agent_led_by(leader: Process, name: &str) -> Option<Process> {
    use libproc::processes::{ProcFilter, pids_by_type};
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
    let pids = pids_by_type(ProcFilter::ByProgramGroup { pgrpid: leader.pid }).ok()?;
    let wanted: Vec<Pid> = pids.iter().map(|p| Pid::from_u32(*p)).collect();
    let mut sys = sysinfo::System::new().ok()?;
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&wanted),
        false,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always),
    );
    let agents = wanted.iter().filter_map(|pid| {
        let argv: Vec<_> = sys.process(*pid)?.cmd().iter().map(|a| a.to_string_lossy()).collect();
        (crate::activity::agent_itself(&argv) == Some(name))
            .then(|| Process::of(pid.as_u32()))
            .flatten()
    });
    // The first one started: a child it forks looks the same until it runs its own program.
    agents.min_by_key(|p| (p.started, p.pid != leader.pid))
}
