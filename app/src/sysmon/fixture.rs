//! A fixed minute of readings for the snapshot scenes and tests.

use super::*;

/// The fixture's tabs, as the chrome scene opens them: the shell each starts with.
#[cfg(any(test, feature = "tooling"))]
pub const FIXTURE_SHELLS: [(usize, u32); 5] = [(0, 4100), (1, 4130), (2, 4110), (3, 4180), (4, 4140)];

/// A fixed minute of readings for the snapshot scene and tests, so they draw the same anywhere;
/// `tabs` are the open ones, in order.
#[cfg(any(test, feature = "tooling"))]
pub fn fixture(tabs: &[TabId]) -> Monitor {
    let shells: Vec<(TabId, u32)> = FIXTURE_SHELLS
        .iter()
        .filter_map(|&(i, pid)| Some((*tabs.get(i)?, pid)))
        .collect();
    let mut m = Monitor::default();
    let procs = vec![
        proc(1, 0, "launchd", 0.4, 40),
        proc(310, 1, "WindowServer", 18.2, 620),
        proc(402, 1, "terminal", 6.5, 210),
        proc(4100, 402, "zsh", 0.0, 6),
        proc(4110, 402, "zsh", 0.0, 6),
        proc(4120, 4110, "claude", 23.7, 480),
        proc(4130, 402, "zsh", 0.0, 6),
        proc(4132, 4130, "nvim", 0.2, 96),
        proc(4140, 402, "zsh", 0.0, 6),
        proc(4142, 4140, "node", 9.3, 212),
        proc(4150, 4142, "esbuild", 2.2, 48),
        proc(4180, 402, "zsh", 0.0, 6),
        proc(4188, 4180, "cargo", 41.0, 350),
        proc(4190, 4188, "rustc", 96.4, 1450),
        proc(512, 1, "Safari", 8.9, 1820),
        proc(530, 1, "mds_stores", 3.1, 120),
        proc(611, 1, "kernel_task", 4.6, 2),
        proc(702, 1, "Mail", 0.8, 260),
        proc(733, 1, "ControlCenter", 0.3, 140),
        proc(820, 1, "postgres", 0.1, 64),
        proc(821, 1, "redis-server", 0.1, 12),
        proc(1077, 1, "mDNSResponder", 0.0, 9),
        proc(3820, 1, "python3.12", 0.0, 31),
    ];
    for i in 0..HISTORY {
        let t = i as f32;
        let wave = |phase: f32, base: f32, amp: f32| (base + amp * (t * 0.21 + phase).sin()).clamp(0.0, 100.0);
        let cores: Vec<f32> = (0..10)
            .map(|c| wave(c as f32 * 0.7, 30.0 + c as f32 * 3.0, 25.0))
            .collect();
        let cpu = cores.iter().sum::<f32>() / cores.len() as f32;
        let sample = Sample {
            at: t as f64,
            cpu,
            cores,
            load: [2.41, 2.10, 1.86],
            memory: Memory {
                total: 24 << 30,
                used: 14 << 30,
                cached: 6 << 30,
                swap_used: 1 << 29,
                swap_total: 2 << 30,
                pressure: Some(32),
            },
            gpu: Some(wave(1.0, 20.0, 12.0)),
            power: Some(Power {
                percent: 76,
                charging: false,
                watts: Some(11.4),
            }),
            rx: (i as u64) * 1_400_000 + ((t * 0.5).sin().abs() * 900_000.0) as u64,
            tx: (i as u64) * 220_000,
            disk: Some(Disk {
                free: 312 << 30,
                total: 994 << 30,
            }),
            procs: procs.clone(),
        };
        m.push(sample, &shells);
    }
    m.selected = Some(4120);
    m.ports = Some(Ok(ports::fixture()));
    m.port_selected = Some((4142, ports::Proto::Tcp, 3000));
    m
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn proc(pid: u32, ppid: u32, name: &str, cpu: f32, mib: u64) -> Proc {
    let user = if pid < 1000 && name != "terminal" { "root" } else { "me" };
    Proc {
        pid,
        ppid,
        name: name.into(),
        cpu,
        mem: mib << 20,
        user: user.into(),
        time: u64::from(pid % 97) * 61_000 + (cpu * 9_000.0) as u64,
    }
}
