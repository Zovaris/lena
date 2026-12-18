//! What a sample holds and how the process table is ordered, filtered and owned.

use super::*;

/// Seconds of history the charts keep, one sample a second.
pub const HISTORY: usize = 60;

/// A fixed number of the latest values, oldest first, dropping the oldest when full.
#[derive(Debug, Clone, PartialEq)]
pub struct Ring {
    buf: Vec<f32>,
    /// Where the oldest value is once the ring is full.
    start: usize,
    cap: usize,
}

impl Ring {
    pub fn new(cap: usize) -> Self {
        Ring {
            buf: Vec::with_capacity(cap),
            start: 0,
            cap: cap.max(1),
        }
    }

    pub fn push(&mut self, v: f32) {
        if self.buf.len() < self.cap {
            self.buf.push(v);
        } else {
            self.buf[self.start] = v;
            self.start = (self.start + 1) % self.cap;
        }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    #[cfg(test)]
    pub fn capacity(&self) -> usize {
        self.cap
    }

    /// The values oldest first.
    pub fn iter(&self) -> impl Iterator<Item = f32> + '_ {
        self.buf[self.start..].iter().chain(&self.buf[..self.start]).copied()
    }

    #[cfg(test)]
    pub fn last(&self) -> Option<f32> {
        if self.buf.is_empty() {
            None
        } else {
            Some(self.buf[(self.start + self.buf.len() - 1) % self.buf.len()])
        }
    }

    pub fn max(&self) -> f32 {
        self.iter().fold(0.0, f32::max)
    }
}

/// Bytes a second between two readings of a counter `secs` apart. A counter that went back (an
/// interface that reset) or no time passing gives no rate rather than a spike.
pub fn rate(before: u64, now: u64, secs: f64) -> f64 {
    if secs <= 0.0 || now < before {
        0.0
    } else {
        (now - before) as f64 / secs
    }
}

/// Memory, in bytes, and how hard the system works to keep it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Memory {
    pub total: u64,
    /// Active, wired and compressed, as Activity Monitor counts "Memory Used".
    pub used: u64,
    /// File-backed pages the system can drop when it needs room.
    pub cached: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    /// Memory pressure in percent: 100 minus the share the kernel reports free.
    pub pressure: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Power {
    pub percent: u8,
    pub charging: bool,
    /// What the machine draws, in watts, when the battery reports it.
    pub watts: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Disk {
    pub free: u64,
    pub total: u64,
}

/// One process.
#[derive(Debug, Clone, PartialEq)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
    /// Percent of one core.
    pub cpu: f32,
    /// Resident memory in bytes.
    pub mem: u64,
    /// Who runs it: the user's name, `root`, or a uid.
    pub user: String,
    /// CPU time it has used, in milliseconds.
    pub time: u64,
}

/// One reading of the machine.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sample {
    /// Seconds since the sampler started, for the rates.
    pub at: f64,
    /// Share of all cores in use, in percent.
    pub cpu: f32,
    pub cores: Vec<f32>,
    /// Load averages over one, five and fifteen minutes.
    pub load: [f64; 3],
    pub memory: Memory,
    /// GPU utilisation in percent, as the driver reports it.
    pub gpu: Option<f32>,
    pub power: Option<Power>,
    /// Bytes received and sent since boot, over every interface but loopback.
    pub rx: u64,
    pub tx: u64,
    /// The startup volume.
    pub disk: Option<Disk>,
    pub procs: Vec<Proc>,
}

/// The process table's order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Cpu,
    Mem,
    Pid,
    Name,
}

impl Sort {
    pub const ALL: [Sort; 4] = [Sort::Pid, Sort::Name, Sort::Cpu, Sort::Mem];
}

/// The processes matching `filter` (part of the name, any case, or the start of the pid), in
/// `sort`'s order: the busiest first for CPU and memory, ascending for pid and name, ties broken
/// by pid so rows do not swap places between samples.
pub fn rows<'a>(procs: &'a [Proc], filter: &str, sort: Sort) -> Vec<&'a Proc> {
    let needle = filter.trim().to_lowercase();
    let mut out: Vec<&Proc> = procs
        .iter()
        .filter(|p| {
            needle.is_empty() || p.name.to_lowercase().contains(&needle) || p.pid.to_string().starts_with(&needle)
        })
        .collect();
    out.sort_by(|a, b| {
        let by = match sort {
            Sort::Cpu => b.cpu.total_cmp(&a.cpu),
            Sort::Mem => b.mem.cmp(&a.mem),
            Sort::Pid => a.pid.cmp(&b.pid),
            Sort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        };
        by.then(a.pid.cmp(&b.pid))
    });
    out
}

/// Which tab started each process: the processes under each of `roots` (a tab's index and one
/// of its panes' shells), roots included. A process under two roots goes to the first.
pub fn owners(procs: &[Proc], roots: &[(usize, u32)]) -> HashMap<u32, usize> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for p in procs {
        children.entry(p.ppid).or_default().push(p.pid);
    }
    let mut out = HashMap::new();
    for &(tab, root) in roots {
        let mut stack = vec![root];
        while let Some(pid) = stack.pop() {
            if let std::collections::hash_map::Entry::Vacant(e) = out.entry(pid) {
                e.insert(tab);
                stack.extend(children.get(&pid).into_iter().flatten());
            }
        }
    }
    out
}

/// How long a process asked to end may take before the monitor offers to force it.
pub const GRACE: Duration = Duration::from_secs(3);

/// A process waiting for Return: to be asked to end (SIGTERM), or, once it outlived that, to
/// be forced (SIGKILL).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ending {
    pub pid: u32,
    pub name: String,
    pub force: bool,
}

/// Rows the table draws at most; the filter finds the rest.
pub const MAX_ROWS: usize = 80;

/// The monitor's two pages.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Processes,
    Ports,
}
