//! Processes told apart for certain. A process id alone is not enough: the system gives it to
//! another process later.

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
}
