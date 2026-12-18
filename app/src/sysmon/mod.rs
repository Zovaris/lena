//! The system monitor: a native pane in place of `btop`. A background thread samples the
//! machine once a second, only while the pane shows (see [`poll`]); the pane redraws only when a
//! sample arrives. It keeps a minute of history for the charts and lists the processes, sorted
//! and filtered as you type, with the ones running in this terminal's panes picked out.

mod sample;
pub mod view;

use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant};

use rune::{Key, KeyEvent};

pub use sample::Sampler;

use crate::State;
use crate::panes::{PaneKind, Tool};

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
}

/// One reading of the machine.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sample {
    /// Seconds since the sampler started, for the rates.
    pub at: f64,
    /// Share of all cores in use, in percent.
    pub cpu: f32,
    pub cores: Vec<f32>,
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

/// The processes under `roots` (the panes' shells), roots included.
pub fn descendants(procs: &[Proc], roots: &[u32]) -> BTreeSet<u32> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for p in procs {
        children.entry(p.ppid).or_default().push(p.pid);
    }
    let mut out = BTreeSet::new();
    let mut stack: Vec<u32> = roots.to_vec();
    while let Some(pid) = stack.pop() {
        if out.insert(pid) {
            stack.extend(children.get(&pid).into_iter().flatten());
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

/// What the pane shows and the thread that samples for it.
#[derive(Default)]
pub struct Monitor {
    pub sample: Option<Sample>,
    pub cpu: Option<Ring>,
    pub cores: Vec<Ring>,
    pub rx: Option<Ring>,
    pub tx: Option<Ring>,
    /// The latest rates in bytes a second.
    pub rates: (f64, f64),
    pub sort: Sort,
    pub filter: String,
    /// The selected process.
    pub selected: Option<u32>,
    /// The process waiting for Return to be ended or forced.
    pub confirm: Option<Ending>,
    /// Processes asked to end, and when: one still running after [`GRACE`] is offered a force
    /// quit.
    pub asked: Vec<(u32, String, Instant)>,
    /// Processes running in this terminal's panes.
    pub ours: BTreeSet<u32>,
    sampler: Option<Sampler>,
}

impl Monitor {
    /// Takes in a new sample: the history, the rates and the panes' processes.
    pub fn push(&mut self, sample: Sample, shells: &[u32]) {
        let ring = || Ring::new(HISTORY);
        if let Some(prev) = &self.sample {
            let secs = sample.at - prev.at;
            self.rates = (rate(prev.rx, sample.rx, secs), rate(prev.tx, sample.tx, secs));
            self.rx.get_or_insert_with(ring).push(self.rates.0 as f32);
            self.tx.get_or_insert_with(ring).push(self.rates.1 as f32);
        }
        self.cpu.get_or_insert_with(ring).push(sample.cpu);
        if self.cores.len() != sample.cores.len() {
            self.cores = sample.cores.iter().map(|_| ring()).collect();
        }
        for (r, v) in self.cores.iter_mut().zip(&sample.cores) {
            r.push(*v);
        }
        self.ours = descendants(&sample.procs, shells);
        self.sample = Some(sample);
    }

    /// The rows the table shows now.
    pub fn rows(&self) -> Vec<&Proc> {
        let procs = self.sample.as_ref().map_or(&[][..], |s| &s.procs);
        let mut rows = rows(procs, &self.filter, self.sort);
        rows.truncate(MAX_ROWS);
        rows
    }

    fn step(&mut self, by: isize) {
        let rows = self.rows();
        if rows.is_empty() {
            return;
        }
        let at = self.selected.and_then(|pid| rows.iter().position(|p| p.pid == pid));
        let next = match at {
            Some(i) => (i as isize + by).clamp(0, rows.len() as isize - 1) as usize,
            None => 0,
        };
        self.selected = Some(rows[next].pid);
    }

    /// Asks to end the selected process.
    pub fn ask_kill(&mut self) {
        let procs = self.sample.as_ref().map_or(&[][..], |s| &s.procs);
        self.confirm = self
            .selected
            .and_then(|pid| procs.iter().find(|p| p.pid == pid))
            .map(|p| Ending {
                pid: p.pid,
                name: p.name.clone(),
                force: false,
            });
    }

    /// Return on the question: the process and the signal to send it. A process asked to end
    /// is remembered, so it can be forced if it stays.
    pub fn confirmed(&mut self, now: Instant) -> Option<(u32, Signal)> {
        let Ending { pid, name, force } = self.confirm.take()?;
        if force {
            return Some((pid, Signal::Kill));
        }
        self.asked.retain(|(p, ..)| *p != pid);
        self.asked.push((pid, name, now));
        Some((pid, Signal::Term))
    }

    /// Forgets the processes that ended, and offers to force the first one still running
    /// [`GRACE`] after it was asked to end, unless a question is already open. True when
    /// that changed what shows.
    pub fn check_asked(&mut self, now: Instant, alive: impl Fn(u32) -> bool) -> bool {
        let before = self.asked.len();
        self.asked.retain(|(pid, ..)| alive(*pid));
        let mut changed = self.asked.len() != before;
        if self.confirm.is_none()
            && let Some(i) = self.asked.iter().position(|(.., at)| now.duration_since(*at) >= GRACE)
        {
            let (pid, name, _) = self.asked.remove(i);
            self.confirm = Some(Ending { pid, name, force: true });
            changed = true;
        }
        changed
    }
}

/// What ends a process: asked politely, or forced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Term,
    Kill,
}

impl Signal {
    fn flag(self) -> &'static str {
        match self {
            Signal::Term => "-TERM",
            Signal::Kill => "-KILL",
        }
    }
}

/// Whether the active tab shows a system pane: the only time the sampler runs.
pub fn visible(s: &State) -> bool {
    let tab = &s.tabs[s.active];
    let kind = PaneKind::Tool(Tool::System);
    tab.panes.iter().any(|p| p.kind == kind) && {
        let (rects, _) = tab.layout.layout([0.0, 0.0, 1000.0, 1000.0]);
        rects
            .iter()
            .any(|(id, _)| tab.pane(*id).is_some_and(|p| p.kind == kind))
    }
}

/// Starts or stops the sampler as the pane shows or hides, and takes its latest sample; true
/// when there is something new to draw.
pub fn poll(s: &mut State) -> bool {
    // Scenes draw fixed readings; only the real app samples.
    let show = s.probing && s.wake.is_some() && visible(s);
    match (&s.monitor.sampler, show) {
        (None, true) => {
            if let Some(wake) = &s.wake {
                match Sampler::start(wake.clone()) {
                    Ok(sampler) => s.monitor.sampler = Some(sampler),
                    Err(e) => eprintln!("terminal: cannot start the system monitor: {e}"),
                }
            }
        }
        (Some(_), false) => s.monitor.sampler = None,
        _ => {}
    }
    let Some(sample) = s.monitor.sampler.as_ref().and_then(Sampler::latest) else {
        return false;
    };
    let shells: Vec<u32> = s.tabs.iter().flat_map(|t| t.pids()).collect();
    let running: BTreeSet<u32> = sample.procs.iter().map(|p| p.pid).collect();
    s.monitor.push(sample, &shells);
    s.monitor.check_asked(Instant::now(), |pid| running.contains(&pid));
    true
}

/// Whether the focused pane is the system monitor, which takes the keys.
pub fn focused(s: &State) -> bool {
    s.tabs[s.active].focused().kind == PaneKind::Tool(Tool::System)
}

/// A key in the focused monitor: typing filters, ↑ and ↓ select, ⌘⌫ asks to end the selected
/// process and Return confirms, Escape cancels or clears the filter. Other ⌘ shortcuts pass on.
pub fn on_key(m: &mut Monitor, ev: &KeyEvent) -> bool {
    if m.confirm.is_some() {
        match ev.key {
            Key::Enter => {
                if let Some((pid, signal)) = m.confirmed(Instant::now()) {
                    end(pid, signal);
                }
            }
            Key::Escape => m.confirm = None,
            _ if ev.mods.cmd => return false,
            _ => {}
        }
        return true;
    }
    match &ev.key {
        Key::Backspace if ev.mods.cmd => m.ask_kill(),
        Key::Delete if !ev.mods.cmd => m.ask_kill(),
        _ if ev.mods.cmd || ev.mods.ctrl => return false,
        Key::Backspace if ev.mods.alt => m.filter.clear(),
        Key::Backspace => {
            m.filter.pop();
        }
        Key::Escape if !m.filter.is_empty() => m.filter.clear(),
        Key::Escape => m.selected = None,
        Key::Up => m.step(-1),
        Key::Down => m.step(1),
        Key::Tab => {
            let i = Sort::ALL.iter().position(|s| *s == m.sort).unwrap_or(0);
            m.sort = Sort::ALL[(i + 1) % Sort::ALL.len()];
        }
        Key::Text(t) if !ev.mods.alt => m.filter.extend(t.chars().filter(|c| !c.is_control())),
        _ => return false,
    }
    true
}

/// Sends process `pid` `signal`, off the UI thread.
fn end(pid: u32, signal: Signal) {
    std::thread::spawn(move || {
        let _ = std::process::Command::new("kill")
            .args([signal.flag(), &pid.to_string()])
            .status();
    });
}

/// A fixed minute of readings for the snapshot scene and tests, so they draw the same anywhere.
pub fn fixture() -> Monitor {
    let mut m = Monitor::default();
    let procs = vec![
        proc(1, 0, "launchd", 0.4, 40),
        proc(310, 1, "WindowServer", 18.2, 620),
        proc(402, 1, "terminal", 6.5, 210),
        proc(4100, 402, "zsh", 0.0, 6),
        proc(4120, 4100, "claude", 23.7, 480),
        proc(4188, 4120, "cargo", 41.0, 350),
        proc(4190, 4188, "rustc", 96.4, 1450),
        proc(512, 1, "Safari", 8.9, 1820),
        proc(530, 1, "mds_stores", 3.1, 120),
        proc(611, 1, "kernel_task", 4.6, 2),
        proc(702, 1, "Mail", 0.8, 260),
        proc(733, 1, "Finder", 0.3, 140),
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
        m.push(sample, &[4100]);
    }
    m.selected = Some(4120);
    m
}

fn proc(pid: u32, ppid: u32, name: &str, cpu: f32, mib: u64) -> Proc {
    Proc {
        pid,
        ppid,
        name: name.into(),
        cpu,
        mem: mib << 20,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

    #[test]
    fn the_ring_keeps_the_latest_values_oldest_first() {
        let mut r = Ring::new(3);
        assert_eq!((r.len(), r.last()), (0, None));
        for v in [1.0, 2.0] {
            r.push(v);
        }
        assert_eq!(r.iter().collect::<Vec<_>>(), [1.0, 2.0]);
        for v in [3.0, 4.0, 5.0] {
            r.push(v);
        }
        assert_eq!(r.iter().collect::<Vec<_>>(), [3.0, 4.0, 5.0]);
        assert_eq!((r.len(), r.capacity(), r.last(), r.max()), (3, 3, Some(5.0), 5.0));
    }

    #[test]
    fn rates_divide_by_the_time_and_ignore_resets() {
        assert_eq!(rate(1_000, 3_000, 2.0), 1_000.0);
        assert_eq!(rate(1_000, 1_000, 1.0), 0.0);
        assert_eq!(rate(5_000, 100, 1.0), 0.0, "a counter that reset");
        assert_eq!(rate(0, 100, 0.0), 0.0, "no time passed");
        assert_eq!(rate(0, 1_500, 0.5), 3_000.0);
    }

    #[test]
    fn pushing_samples_fills_the_history_and_the_rates() {
        let mut m = Monitor::default();
        let at = |at: f64, rx: u64| Sample {
            at,
            cpu: at as f32,
            cores: vec![1.0, 2.0],
            rx,
            tx: rx / 2,
            ..Sample::default()
        };
        m.push(at(0.0, 0), &[]);
        assert_eq!(m.rates, (0.0, 0.0));
        assert!(m.rx.is_none(), "no rate before a second sample");
        m.push(at(2.0, 4_000), &[]);
        assert_eq!(m.rates, (2_000.0, 1_000.0));
        assert_eq!(m.cpu.as_ref().unwrap().iter().collect::<Vec<_>>(), [0.0, 2.0]);
        assert_eq!(m.cores.len(), 2);
        for i in 0..100 {
            m.push(at(3.0 + f64::from(i), 4_000), &[]);
        }
        assert_eq!(m.cpu.as_ref().unwrap().len(), HISTORY);
        assert_eq!(m.rx.as_ref().unwrap().last(), Some(0.0));
    }

    fn table() -> Vec<Proc> {
        vec![
            proc(30, 1, "Safari", 5.0, 900),
            proc(12, 1, "zsh", 0.0, 5),
            proc(44, 12, "claude", 20.0, 400),
            proc(45, 44, "node", 20.0, 100),
            proc(7, 1, "safaribookmarksd", 0.1, 20),
        ]
    }

    fn pids(rows: &[&Proc]) -> Vec<u32> {
        rows.iter().map(|p| p.pid).collect()
    }

    #[test]
    fn rows_sort_by_each_column_with_ties_by_pid() {
        let t = table();
        assert_eq!(pids(&rows(&t, "", Sort::Cpu)), [44, 45, 30, 7, 12]);
        assert_eq!(pids(&rows(&t, "", Sort::Mem)), [30, 44, 45, 7, 12]);
        assert_eq!(pids(&rows(&t, "", Sort::Pid)), [7, 12, 30, 44, 45]);
        assert_eq!(pids(&rows(&t, "", Sort::Name)), [44, 45, 30, 7, 12]);
    }

    #[test]
    fn rows_filter_by_name_in_any_case_or_by_pid() {
        let t = table();
        assert_eq!(pids(&rows(&t, "SAFARI", Sort::Cpu)), [30, 7]);
        assert_eq!(pids(&rows(&t, " 4", Sort::Pid)), [44, 45]);
        assert!(rows(&t, "nothing", Sort::Cpu).is_empty());
    }

    #[test]
    fn the_panes_processes_are_the_shells_and_what_they_started() {
        let t = table();
        assert_eq!(descendants(&t, &[12]).into_iter().collect::<Vec<_>>(), [12, 44, 45]);
        assert!(descendants(&t, &[]).is_empty());
    }

    fn key(key: Key, mods: Mods) -> KeyEvent {
        KeyEvent { key, mods }
    }

    #[test]
    fn keys_filter_select_and_confirm_before_ending_a_process() {
        let mut m = Monitor::default();
        m.push(
            Sample {
                procs: table(),
                ..Sample::default()
            },
            &[12],
        );
        let none = Mods::default();
        let cmd = Mods {
            cmd: true,
            ..Mods::default()
        };
        assert!(on_key(&mut m, &key(Key::Text("sa".into()), none)));
        assert_eq!(m.filter, "sa");
        assert!(on_key(&mut m, &key(Key::Down, none)));
        assert_eq!(m.selected, Some(30));
        assert!(on_key(&mut m, &key(Key::Down, none)));
        assert_eq!(m.selected, Some(7));
        assert!(!on_key(&mut m, &key(Key::Text("t".into()), cmd)), "⌘ shortcuts pass on");
        assert!(on_key(&mut m, &key(Key::Backspace, cmd)));
        assert_eq!(
            m.confirm,
            Some(Ending {
                pid: 7,
                name: "safaribookmarksd".into(),
                force: false
            })
        );
        assert!(on_key(&mut m, &key(Key::Escape, none)));
        assert_eq!(m.confirm, None, "Escape cancels");
        assert!(on_key(&mut m, &key(Key::Escape, none)));
        assert!(m.filter.is_empty());
        assert!(on_key(&mut m, &key(Key::Tab, none)));
        assert_eq!(m.sort, Sort::Mem);
        assert_eq!(m.ours.iter().copied().collect::<Vec<_>>(), [12, 44, 45]);
    }

    #[test]
    fn a_process_that_outlives_the_grace_is_offered_a_force_quit() {
        let mut m = Monitor::default();
        m.push(
            Sample {
                procs: table(),
                ..Sample::default()
            },
            &[],
        );
        let start = Instant::now();
        m.selected = Some(30);
        m.ask_kill();
        assert_eq!(m.confirmed(start), Some((30, Signal::Term)), "Return asks it to end");
        assert!(m.confirm.is_none());
        let alive = |pid| pid == 30;
        assert!(
            !m.check_asked(start + Duration::from_secs(2), alive),
            "still in its grace"
        );
        assert!(m.check_asked(start + GRACE, alive));
        let force = m.confirm.clone().unwrap();
        assert_eq!((force.pid, force.force), (30, true));
        assert_eq!(m.confirmed(start + GRACE), Some((30, Signal::Kill)), "Return forces it");
        assert!(m.asked.is_empty());

        m.selected = Some(44);
        m.ask_kill();
        m.confirmed(start);
        assert!(m.check_asked(start + GRACE, |_| false), "it ended: forgotten");
        assert!(m.asked.is_empty() && m.confirm.is_none());
    }

    #[test]
    fn the_fixture_has_a_minute_of_history() {
        let m = fixture();
        assert_eq!(m.cpu.as_ref().unwrap().len(), HISTORY);
        assert_eq!(m.cores.len(), 10);
        assert!(m.rates.0 > 0.0);
        assert!(m.ours.contains(&4190));
    }
}
