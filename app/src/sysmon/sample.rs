//! The monitor's sampling thread. `sysinfo` reads the cores, swap, processes, network counters
//! and disks through the kernel's own interfaces; the rest comes from tools every Mac has and
//! that need no root: `vm_stat` for used and cached memory, `sysctl` for memory pressure and
//! `ioreg` for the GPU's utilisation and the battery's charge and power draw. The Neural Engine
//! and per-cluster power need `powermetrics`, which needs root, so the monitor leaves them out.

use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use rune::Waker;
use sysinfo::{Disks, Networks, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use super::{Disk, Memory, Power, Proc, Sample};

/// How often the monitor samples.
const PERIOD: Duration = Duration::from_secs(1);

/// The UI side of the thread; dropping it stops the thread at its next tick.
pub struct Sampler {
    samples: Receiver<Sample>,
    _stop: Sender<()>,
}

impl Sampler {
    /// Starts sampling once a second; `wake` is called when a sample is ready.
    pub fn start(wake: Waker) -> std::io::Result<Self> {
        let (stop, stopped) = channel::<()>();
        let (tx, samples) = channel();
        std::thread::Builder::new()
            .name("system monitor".into())
            .spawn(move || {
                let start = Instant::now();
                let Ok(mut sys) = System::new() else { return };
                let (Ok(mut nets), Ok(mut disks)) = (Networks::new(), Disks::new()) else {
                    return;
                };
                loop {
                    let sample = sample(&mut sys, &mut nets, &mut disks, start.elapsed().as_secs_f64());
                    if tx.send(sample).is_err() {
                        return;
                    }
                    wake();
                    match stopped.recv_timeout(PERIOD) {
                        Err(RecvTimeoutError::Timeout) => {}
                        _ => return,
                    }
                }
            })?;
        Ok(Sampler { samples, _stop: stop })
    }

    /// The latest sample, if a new one arrived.
    pub fn latest(&self) -> Option<Sample> {
        self.samples.try_iter().last()
    }
}

fn sample(sys: &mut System, nets: &mut Networks, disks: &mut Disks, at: f64) -> Sample {
    sys.refresh_cpu_usage();
    sys.refresh_memory();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_cpu()
            .with_memory()
            .with_user(UpdateKind::OnlyIfNotSet),
    );
    // The user's own processes say the user's name, the system's say root; others their uid.
    let me = sys
        .process(sysinfo::Pid::from_u32(std::process::id()))
        .and_then(|p| p.user_id())
        .map(|u| **u);
    let name = std::env::var("USER").unwrap_or_default();
    let user = |uid: Option<u32>| match uid {
        Some(0) => "root".to_string(),
        Some(u) if Some(u) == me && !name.is_empty() => name.clone(),
        Some(u) => u.to_string(),
        None => String::new(),
    };
    nets.refresh(true);
    disks.refresh(true);
    let procs = sys
        .processes()
        .values()
        .map(|p| Proc {
            pid: p.pid().as_u32(),
            ppid: p.parent().map_or(0, |pp| pp.as_u32()),
            name: p.name().to_string_lossy().into_owned(),
            cpu: p.cpu_usage(),
            mem: p.memory(),
            user: user(p.user_id().map(|u| **u)),
            time: p.accumulated_cpu_time(),
        })
        .collect();
    let (rx, tx) = nets
        .iter()
        .filter(|(name, _)| !name.to_string_lossy().starts_with("lo"))
        .fold((0, 0), |(rx, tx), (_, d)| {
            (rx + d.total_received(), tx + d.total_transmitted())
        });
    let disk = disks
        .iter()
        .find(|d| d.mount_point() == std::path::Path::new("/"))
        .map(|d| Disk {
            free: d.available_space(),
            total: d.total_space(),
        });
    let mut memory = run("vm_stat", &[])
        .map(|vm| vm_stat(&vm, sys.total_memory()))
        .unwrap_or_default();
    memory.total = sys.total_memory();
    memory.swap_used = sys.used_swap();
    memory.swap_total = sys.total_swap();
    memory.pressure = run("sysctl", &["-n", "kern.memorystatus_level"])
        .and_then(|s| s.trim().parse::<u8>().ok())
        .map(|free| 100 - free.min(100));
    Sample {
        at,
        cpu: sys.global_cpu_usage(),
        load: System::load_average().map_or([0.0; 3], |l| [l.one, l.five, l.fifteen]),
        cores: sys.cpus().iter().map(|c| c.usage()).collect(),
        memory,
        gpu: run("ioreg", &["-r", "-d", "1", "-c", "IOAccelerator"]).and_then(|s| gpu(&s)),
        power: run("ioreg", &["-r", "-n", "AppleSmartBattery"]).and_then(|s| battery(&s)),
        rx,
        tx,
        disk,
        procs,
    }
}

fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Used (active, wired and compressed) and cached (file-backed) memory from `vm_stat`.
fn vm_stat(out: &str, total: u64) -> Memory {
    let page = out
        .lines()
        .next()
        .and_then(|l| l.split("page size of ").nth(1))
        .and_then(|s| s.split_whitespace().next())
        .and_then(|n| n.parse::<u64>().ok())
        .unwrap_or(16_384);
    let pages = |key: &str| {
        out.lines()
            .find_map(|l| l.strip_prefix(key))
            .and_then(|rest| {
                rest.trim_start_matches(':')
                    .trim()
                    .trim_end_matches('.')
                    .parse::<u64>()
                    .ok()
            })
            .unwrap_or(0)
    };
    let used = (pages("Pages active") + pages("Pages wired down") + pages("Pages occupied by compressor")) * page;
    Memory {
        total,
        used,
        cached: pages("File-backed pages") * page,
        ..Memory::default()
    }
}

/// The value after `"key" = ` in `ioreg` output.
fn number(out: &str, key: &str) -> Option<i64> {
    let at = out.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = out[at..].trim_start().strip_prefix('=')?.trim_start();
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '-'))
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// The GPU's utilisation from the accelerator's performance statistics.
fn gpu(ioreg: &str) -> Option<f32> {
    number(ioreg, "Device Utilization %").map(|n| n.clamp(0, 100) as f32)
}

/// The battery's charge and what the machine draws: the adapter's input when telemetry reports
/// it, else voltage times current out of the battery. `None` on machines without a battery.
fn battery(ioreg: &str) -> Option<Power> {
    let max = number(ioreg, "MaxCapacity").filter(|m| *m > 0)?;
    let current = number(ioreg, "CurrentCapacity")?;
    // Since Apple silicon, the capacities are already a percentage.
    let percent = if max == 100 { current } else { current * 100 / max };
    let charging = ioreg.contains("\"IsCharging\" = Yes");
    let telemetry = number(ioreg, "SystemPowerIn")
        .filter(|w| *w > 0)
        .map(|mw| mw as f32 / 1000.0);
    let discharge = number(ioreg, "Voltage")
        .zip(number(ioreg, "InstantAmperage").or_else(|| number(ioreg, "Amperage")))
        .map(|(mv, ma)| (mv as f32 * ma as f32).abs() / 1_000_000.0)
        .filter(|w| *w > 0.0);
    Some(Power {
        percent: percent.clamp(0, 100) as u8,
        charging,
        watts: telemetry.or(discharge),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const VM_STAT: &str = "Mach Virtual Memory Statistics: (page size of 16384 bytes)
Pages free:                               10000.
Pages active:                            300000.
Pages inactive:                          290000.
Pages wired down:                        100000.
File-backed pages:                       200000.
Pages occupied by compressor:             50000.
";

    #[test]
    fn vm_stat_gives_used_and_cached_memory() {
        let m = vm_stat(VM_STAT, 24 << 30);
        assert_eq!(m.used, 450_000 * 16_384);
        assert_eq!(m.cached, 200_000 * 16_384);
        assert_eq!(m.total, 24 << 30);
    }

    #[test]
    fn the_gpu_reads_its_utilisation() {
        let out = r#"    | "PerformanceStatistics" = {"In use system memory"=123,"Device Utilization %"=37,"Renderer Utilization %"=30}"#;
        assert_eq!(gpu(out), Some(37.0));
        assert_eq!(gpu("nothing"), None);
    }

    #[test]
    fn the_battery_reads_its_charge_and_power_draw() {
        let out = r#"
      "MaxCapacity" = 100
      "CurrentCapacity" = 81
      "IsCharging" = No
      "Voltage" = 12500
      "InstantAmperage" = -900
"#;
        assert_eq!(
            battery(out),
            Some(Power {
                percent: 81,
                charging: false,
                watts: Some(11.25)
            })
        );
        let desktop = r#""MaxCapacity" = 0
"CurrentCapacity" = 0"#;
        assert_eq!(battery(desktop), None);
        let telemetry = r#""MaxCapacity" = 5000 "CurrentCapacity" = 2500 "IsCharging" = Yes "PowerTelemetryData" = {"SystemPowerIn"=23400}"#;
        assert_eq!(
            battery(telemetry),
            Some(Power {
                percent: 50,
                charging: true,
                watts: Some(23.4)
            })
        );
    }
}
