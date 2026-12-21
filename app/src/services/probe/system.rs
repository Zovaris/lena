//! The machine's readings: CPU, memory, battery and disk.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

/// The machine's state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct System {
    /// Share of all cores in use, in percent.
    pub cpu: Option<u8>,
    /// Memory in use and installed.
    pub ram: Option<Memory>,
    /// `None` on machines without one.
    pub battery: Option<Battery>,
    /// Local time as `HH:MM`.
    pub clock: String,
    /// Docker containers running; `None` without Docker.
    pub containers: Option<u32>,
    /// Each running container by name, with the host ports it publishes (empty when none).
    pub ports: Vec<(String, String)>,
    /// The date as `Wed 16 Dec`.
    pub date: String,
    pub network: Network,
    /// Bytes a second received and sent over every interface but loopback.
    pub rate: Option<(u64, u64)>,
    /// The startup disk's free and total bytes.
    pub disk: Option<(u64, u64)>,
    /// Whether the CPU stayed above [`HOT_CPU`] percent for [`HOT_FOR`].
    pub cpu_hot: bool,
}

/// CPU use above this, held for [`HOT_FOR`], takes the warning color.
pub const HOT_CPU: u8 = 90;

/// How long the CPU must stay hot before the bar says so.
pub(super) const HOT_FOR: Duration = Duration::from_secs(10);

/// What the probe keeps between samples: the network counters for a rate, and how long the CPU
/// has been hot.
#[derive(Default)]
pub(super) struct Meter {
    pub(super) nets: Option<sysinfo::Networks>,
    /// The counters last read, and when.
    pub(super) last: Option<(u64, u64, std::time::Instant)>,
    pub(super) hot_since: Option<std::time::Instant>,
}

impl Meter {
    /// Adds the CPU's heat to `system`, and the network rate when `rate` (the bar shows it);
    /// without it no interface counter is read.
    pub(super) fn fill(&mut self, system: &mut System, rate: bool) {
        let now = std::time::Instant::now();
        if !rate {
            self.nets = None;
            self.last = None;
        } else if self.nets.is_none() {
            self.nets = sysinfo::Networks::new_with_refreshed_list().ok();
        }
        if let Some(nets) = &mut self.nets {
            nets.refresh(true);
            let (rx, tx) = nets
                .iter()
                .filter(|(name, _)| !name.to_string_lossy().starts_with("lo"))
                .fold((0u64, 0u64), |(r, t), (_, n)| {
                    (r + n.total_received(), t + n.total_transmitted())
                });
            if let Some((r0, t0, at)) = self.last {
                let secs = now.duration_since(at).as_secs_f64();
                let per = |a: u64, b: u64| crate::sysmon::rate(a, b, secs) as u64;
                system.rate = Some((per(r0, rx), per(t0, tx)));
            }
            self.last = Some((rx, tx, now));
        }
        match system.cpu {
            Some(c) if c > HOT_CPU => {
                let since = *self.hot_since.get_or_insert(now);
                system.cpu_hot = now.duration_since(since) >= HOT_FOR;
            }
            _ => self.hot_since = None,
        }
    }
}

/// Memory in use (active, wired and compressed) and installed, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    pub used: u64,
    pub total: u64,
}

impl Memory {
    /// Used over installed in GiB, as `11.2/24G`: one decimal for what is used, none for a
    /// whole total.
    pub fn label(self) -> String {
        const GIB: f64 = (1u64 << 30) as f64;
        let used = self.used as f64 / GIB;
        let total = self.total as f64 / GIB;
        if (total - total.round()).abs() < 0.05 {
            format!("{used:.1}/{total:.0}G")
        } else {
            format!("{used:.1}/{total:.1}G")
        }
    }
}

/// The readings that need a program but the addresses; `memsize` is the installed memory.
pub(super) fn slow(memsize: Option<u64>) -> System {
    let ram = run("vm_stat", &[])
        .zip(memsize)
        .and_then(|(vm, total)| memory(&vm, total));
    let battery = run("pmset", &["-g", "batt"]).and_then(|s| battery(&s));
    let ps = run("docker", &["ps", "--format", "{{.Names}}\t{{.Ports}}"]);
    let containers = ps
        .as_deref()
        .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count() as u32);
    let ports = ps.as_deref().map(docker_ports).unwrap_or_default();
    System {
        ram,
        battery,
        containers,
        ports,
        ..System::default()
    }
}

/// The startup disk's free and total bytes.
pub(super) fn disk() -> Option<(u64, u64)> {
    sysinfo::Disks::new_with_refreshed_list().ok().and_then(|disks| {
        disks
            .iter()
            .find(|d| d.mount_point() == Path::new("/"))
            .map(|d| (d.available_space(), d.total_space()))
    })
}

/// Active, wired and compressed pages from `vm_stat`, out of `total` bytes installed.
pub(super) fn memory(vm_stat: &str, total: u64) -> Option<Memory> {
    let page: u64 = vm_stat
        .split("page size of ")
        .nth(1)?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let pages = |label: &str| -> Option<u64> {
        let line = vm_stat.lines().find(|l| l.starts_with(label))?;
        line.rsplit(':').next()?.trim().trim_end_matches('.').parse().ok()
    };
    let used = pages("Pages active")? + pages("Pages wired down")? + pages("Pages occupied by compressor")?;
    Some(Memory {
        used: (used * page).min(total),
        total,
    })
}

/// The internal battery from `pmset -g batt`, if there is one.
pub(super) fn battery(pmset: &str) -> Option<Battery> {
    let line = pmset.lines().find(|l| l.contains("InternalBattery"))?;
    let (_, rest) = line.split_once('\t')?;
    let mut fields = rest.split(';').map(str::trim);
    let percent = fields.next()?.trim_end_matches('%').parse().ok()?;
    let state = fields.next().unwrap_or("");
    Some(Battery {
        percent,
        charging: state == "charging" || state == "charged" || state.starts_with("finishing"),
    })
}
