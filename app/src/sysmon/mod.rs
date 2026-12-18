//! The system monitor: a native pane in place of `btop`. A background thread samples the
//! machine once a second, only while the pane shows (see [`poll`]); the pane redraws only when a
//! sample arrives. It keeps a minute of history for the charts and lists the processes, sorted
//! and filtered as you type, each with the tab that started it. Its second page lists the ports
//! listening on this Mac (see [`ports`]), to find and end a forgotten dev server.

pub mod ports;
mod sample;
pub mod view;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use rune::{Key, KeyEvent};

pub use sample::Sampler;

use crate::State;
use crate::panes::{PaneKind, Split, Tool};
use crate::settings::SystemLayout;
use ports::{Port, PortSort, Scanner};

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

/// What the pane shows and the thread that samples for it.
#[derive(Default)]
pub struct Monitor {
    pub page: Page,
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
    /// The tab that started each process running in this terminal's panes.
    pub owners: HashMap<u32, usize>,
    /// The listening ports, once listed; an error says why they cannot be.
    pub ports: Option<ports::Listing>,
    pub port_sort: PortSort,
    /// The selected port.
    pub port_selected: Option<(u32, ports::Proto, u16)>,
    sampler: Option<Sampler>,
    scanner: Option<Scanner>,
}

impl Monitor {
    /// Takes in a new sample: the history, the rates and the panes' processes.
    pub fn push(&mut self, sample: Sample, shells: &[(usize, u32)]) {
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
        self.owners = owners(&sample.procs, shells);
        self.sample = Some(sample);
    }

    /// The rows the table shows now.
    pub fn rows(&self) -> Vec<&Proc> {
        let procs = self.sample.as_ref().map_or(&[][..], |s| &s.procs);
        let mut rows = rows(procs, &self.filter, self.sort);
        rows.truncate(MAX_ROWS);
        rows
    }

    /// A process's resident memory, when the last sample saw it.
    pub fn mem(&self, pid: u32) -> u64 {
        self.sample
            .as_ref()
            .and_then(|s| s.procs.iter().find(|p| p.pid == pid))
            .map_or(0, |p| p.mem)
    }

    /// The ports the view shows now.
    pub fn port_rows(&self) -> Vec<&Port> {
        let Some(Ok(list)) = &self.ports else {
            return Vec::new();
        };
        let mem: HashMap<u32, u64> = self
            .sample
            .as_ref()
            .map(|s| s.procs.iter().map(|p| (p.pid, p.mem)).collect())
            .unwrap_or_default();
        ports::rows(list, &self.filter, self.port_sort, |pid| {
            mem.get(&pid).copied().unwrap_or(0)
        })
    }

    /// The selected port, while it is listed.
    pub fn selected_port(&self) -> Option<&Port> {
        let id = self.port_selected?;
        self.port_rows().into_iter().find(|p| p.id() == id)
    }

    fn step(&mut self, by: isize) {
        if self.page == Page::Ports {
            let rows = self.port_rows();
            if rows.is_empty() {
                return;
            }
            let at = self.port_selected.and_then(|id| rows.iter().position(|p| p.id() == id));
            let next = match at {
                Some(i) => (i as isize + by).clamp(0, rows.len() as isize - 1) as usize,
                None => 0,
            };
            self.port_selected = Some(rows[next].id());
            return;
        }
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

    /// Asks to end the selected process, or the selected port's owner.
    pub fn ask_kill(&mut self) {
        if self.page == Page::Ports {
            self.confirm = self.selected_port().map(|p| Ending {
                pid: p.pid,
                name: p.name.clone(),
                force: false,
            });
            return;
        }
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
    /// Shows `page`; the filter and the selection are the old page's, so they are cleared.
    pub fn show(&mut self, page: Page) {
        if self.page != page {
            self.page = page;
            self.filter.clear();
            self.confirm = None;
        }
    }

    /// The next order for the page shown.
    fn next_sort(&mut self) {
        match self.page {
            Page::Processes => {
                let i = Sort::ALL.iter().position(|s| *s == self.sort).unwrap_or(0);
                self.sort = Sort::ALL[(i + 1) % Sort::ALL.len()];
            }
            Page::Ports => {
                let i = PortSort::ALL.iter().position(|s| *s == self.port_sort).unwrap_or(0);
                self.port_sort = PortSort::ALL[(i + 1) % PortSort::ALL.len()];
            }
        }
    }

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

/// Starts or stops the sampler (and the ports' listing, on that page) as the pane shows or
/// hides, and takes their latest readings; true when there is something new to draw.
pub fn poll(s: &mut State) -> bool {
    // Scenes draw fixed readings; only the real app samples.
    let show = s.probing && s.wake.is_some() && visible(s);
    let m = &mut s.monitor;
    match (&m.sampler, show, &s.wake) {
        (None, true, Some(wake)) => match Sampler::start(wake.clone()) {
            Ok(sampler) => m.sampler = Some(sampler),
            Err(e) => eprintln!("lena: cannot start the system monitor: {e}"),
        },
        (Some(_), false, _) => m.sampler = None,
        _ => {}
    }
    let list = show && m.page == Page::Ports;
    match (&m.scanner, list, &s.wake) {
        (None, true, Some(wake)) => match Scanner::start(wake.clone()) {
            Ok(scanner) => m.scanner = Some(scanner),
            Err(e) => eprintln!("lena: cannot list the ports: {e}"),
        },
        (Some(_), false, _) => m.scanner = None,
        _ => {}
    }
    let mut changed = false;
    if let Some(listing) = m.scanner.as_ref().and_then(Scanner::latest) {
        m.ports = Some(listing);
        changed = true;
    }
    let Some(sample) = m.sampler.as_ref().and_then(Sampler::latest) else {
        return changed;
    };
    let shells: Vec<(usize, u32)> = s
        .tabs
        .iter()
        .enumerate()
        .flat_map(|(i, t)| t.pids().map(move |pid| (i, pid)))
        .collect();
    let running: std::collections::BTreeSet<u32> = sample.procs.iter().map(|p| p.pid).collect();
    let m = &mut s.monitor;
    m.push(sample, &shells);
    m.check_asked(Instant::now(), |pid| running.contains(&pid));
    true
}

/// Whether the focused pane is the system monitor, which takes the keys.
pub fn focused(s: &State) -> bool {
    s.tabs[s.active].focused().kind == PaneKind::Tool(Tool::System)
}

/// Shows the ports: on the monitor in this tab, opened beside the focused pane when there is
/// none, and focused.
pub fn open_ports(s: &mut State) {
    let kind = PaneKind::Tool(Tool::System);
    let tab = &s.tabs[s.active];
    match tab.panes.iter().find(|p| p.kind == kind).map(|p| p.id) {
        Some(id) => s.tabs[s.active].layout.focus = id,
        None => s.open_tool(Tool::System, Split::Right),
    }
    s.monitor.show(Page::Ports);
}

/// Switches the monitor between its strip and its rail, and remembers it.
pub fn toggle_layout(s: &mut State) {
    s.settings.system_layout = match s.settings.system_layout {
        SystemLayout::Strip => SystemLayout::Rail,
        SystemLayout::Rail => SystemLayout::Strip,
    };
    s.changed(&["system-layout"]);
}

/// Goes to the tab that started the selected process.
pub fn go_to_owner(s: &mut State) {
    if let Some(tab) = s.monitor.selected.and_then(|pid| s.monitor.owners.get(&pid).copied())
        && tab < s.tabs.len()
    {
        s.active = tab;
    }
}

/// A key in the focused monitor: typing filters, ↑ and ↓ select, Tab changes the order, Return
/// goes to the process's tab or opens the port, ⌘⌫ asks to end the selected process and Return
/// confirms, Escape cancels or clears the filter. ⌃P switches between processes and ports, ⌃L
/// between the strip and the rail. Other ⌘ shortcuts pass on.
pub fn on_key(s: &mut State, ev: &KeyEvent) -> bool {
    let m = &mut s.monitor;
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
    let control = |c: char| match &ev.key {
        Key::Command(k) => ev.mods.ctrl && !ev.mods.cmd && k.eq_ignore_ascii_case(&c),
        _ => false,
    };
    if control('l') {
        toggle_layout(s);
        return true;
    }
    if control('p') {
        let page = match m.page {
            Page::Processes => Page::Ports,
            Page::Ports => Page::Processes,
        };
        m.show(page);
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
        Key::Escape => {
            m.selected = None;
            m.port_selected = None;
        }
        Key::Up => m.step(-1),
        Key::Down => m.step(1),
        Key::Tab => m.next_sort(),
        Key::Enter => match m.page {
            Page::Processes => go_to_owner(s),
            Page::Ports => {
                if let Some(url) = m.selected_port().filter(|p| p.web()).map(Port::url) {
                    open(url);
                }
            }
        },
        Key::Text(t) if !ev.mods.alt => m.filter.extend(t.chars().filter(|c| !c.is_control())),
        _ => return false,
    }
    true
}

/// Opens `url` in the default browser, off the UI thread.
fn open(url: String) {
    std::thread::spawn(move || {
        let _ = std::process::Command::new("open").arg(url).status();
    });
}

/// Sends process `pid` `signal`, off the UI thread.
fn end(pid: u32, signal: Signal) {
    std::thread::spawn(move || {
        let _ = std::process::Command::new("kill")
            .args([signal.flag(), &pid.to_string()])
            .status();
    });
}

/// The fixture's tabs, as the chrome scene opens them: the shell each starts with.
pub const FIXTURE_SHELLS: [(usize, u32); 5] = [(0, 4100), (1, 4130), (2, 4110), (3, 4180), (4, 4140)];

/// A fixed minute of readings for the snapshot scene and tests, so they draw the same anywhere.
pub fn fixture() -> Monitor {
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
        m.push(sample, &FIXTURE_SHELLS);
    }
    m.selected = Some(4120);
    m.ports = Some(Ok(ports::fixture()));
    m.port_selected = Some((4142, ports::Proto::Tcp, 3000));
    m
}

/// The snapshot scene: the monitor zoomed over the chrome scene's first tab, its readings in
/// a strip, on a fixed minute of readings.
pub fn strip_scene(s: &mut State) {
    crate::chrome_scene(s);
    s.open_tool(Tool::System, Split::Right);
    s.tabs[s.active].layout.zoomed = true;
    s.sidebar = false;
    s.monitor = fixture();
}

/// The strip scene with the readings in a rail.
pub fn rail_scene(s: &mut State) {
    strip_scene(s);
    s.settings.system_layout = SystemLayout::Rail;
}

/// The strip scene on the ports page, a forgotten server selected.
pub fn ports_scene(s: &mut State) {
    strip_scene(s);
    s.monitor.page = Page::Ports;
    s.monitor.port_selected = Some((3820, ports::Proto::Tcp, 8000));
}

fn proc(pid: u32, ppid: u32, name: &str, cpu: f32, mib: u64) -> Proc {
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
        let mut ours: Vec<(u32, usize)> = owners(&t, &[(3, 12)]).into_iter().collect();
        ours.sort_unstable();
        assert_eq!(ours, [(12, 3), (44, 3), (45, 3)]);
        assert!(owners(&t, &[]).is_empty());
        let first: HashMap<u32, usize> = owners(&t, &[(1, 44), (0, 12)]);
        assert_eq!((first[&45], first[&12]), (1, 0), "the first root claims its processes");
    }

    fn key(key: Key, mods: Mods) -> KeyEvent {
        KeyEvent { key, mods }
    }

    #[test]
    fn keys_filter_select_and_confirm_before_ending_a_process() {
        let mut s = crate::init();
        s.monitor.push(
            Sample {
                procs: table(),
                ..Sample::default()
            },
            &[(0, 12)],
        );
        let none = Mods::default();
        let cmd = Mods {
            cmd: true,
            ..Mods::default()
        };
        assert!(on_key(&mut s, &key(Key::Text("sa".into()), none)));
        assert_eq!(s.monitor.filter, "sa");
        assert!(on_key(&mut s, &key(Key::Down, none)));
        assert_eq!(s.monitor.selected, Some(30));
        assert!(on_key(&mut s, &key(Key::Down, none)));
        assert_eq!(s.monitor.selected, Some(7));
        assert!(!on_key(&mut s, &key(Key::Text("t".into()), cmd)), "⌘ shortcuts pass on");
        assert!(on_key(&mut s, &key(Key::Backspace, cmd)));
        assert_eq!(
            s.monitor.confirm,
            Some(Ending {
                pid: 7,
                name: "safaribookmarksd".into(),
                force: false
            })
        );
        assert!(on_key(&mut s, &key(Key::Escape, none)));
        assert_eq!(s.monitor.confirm, None, "Escape cancels");
        assert!(on_key(&mut s, &key(Key::Escape, none)));
        assert!(s.monitor.filter.is_empty());
        assert!(on_key(&mut s, &key(Key::Tab, none)));
        assert_eq!(s.monitor.sort, Sort::Mem);
        assert_eq!(s.monitor.owners.get(&45), Some(&0));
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
    fn ports_select_and_ask_to_end_their_owner() {
        let mut s = crate::init();
        s.monitor = fixture();
        let none = Mods::default();
        let ctrl = Mods {
            ctrl: true,
            ..Mods::default()
        };
        assert!(on_key(&mut s, &key(Key::Command('p'), ctrl)));
        assert_eq!(s.monitor.page, Page::Ports);
        assert!(on_key(&mut s, &key(Key::Text("py".into()), none)));
        assert_eq!(s.monitor.port_rows().len(), 1);
        assert!(on_key(&mut s, &key(Key::Down, none)));
        assert_eq!(s.monitor.port_selected, Some((3820, ports::Proto::Tcp, 8000)));
        assert!(on_key(&mut s, &key(Key::Delete, none)));
        assert_eq!(s.monitor.confirm.as_ref().map(|e| e.pid), Some(3820));
        assert!(on_key(&mut s, &key(Key::Escape, none)));
        assert!(on_key(&mut s, &key(Key::Tab, none)));
        assert_eq!(s.monitor.port_sort, PortSort::Mem);
        assert!(on_key(&mut s, &key(Key::Command('p'), ctrl)));
        assert_eq!(s.monitor.page, Page::Processes);
        assert!(s.monitor.filter.is_empty(), "the filter belongs to its page");
    }

    #[test]
    fn the_layout_switches_and_is_remembered() {
        let mut s = crate::init();
        let ctrl = Mods {
            ctrl: true,
            ..Mods::default()
        };
        assert_eq!(s.settings.system_layout, SystemLayout::Strip);
        assert!(on_key(&mut s, &key(Key::Command('l'), ctrl)));
        assert_eq!(s.settings.system_layout, SystemLayout::Rail);
        assert_eq!(s.settings.value("system-layout").as_deref(), Some("rail"));
    }

    #[test]
    fn the_fixture_has_a_minute_of_history() {
        let m = fixture();
        assert_eq!(m.cpu.as_ref().unwrap().len(), HISTORY);
        assert_eq!(m.cores.len(), 10);
        assert!(m.rates.0 > 0.0);
        assert_eq!(m.owners.get(&4190), Some(&3), "rustc runs under cargo test's tab");
        assert_eq!(m.owners.get(&512), None);
    }

    #[test]
    fn the_scenes_draw_the_strip_the_rail_and_the_ports() {
        let draw = |scene: fn(&mut State), w: f32| {
            let mut s = crate::init();
            scene(&mut s);
            let mut rt = rune::Runtime::new(s, crate::view, (w, 800.0), rune::Env::new(true, 1.0));
            rt.frame(0.0);
            rt
        };
        let a = draw(strip_scene, 1300.0);
        assert!(a.presented("system-strip").is_some() && a.presented("system-rail").is_none());
        assert!(a.presented("col-user").is_some(), "wide: the user column");
        assert!(a.presented("proc-4190").is_some());
        let b = draw(rail_scene, 1300.0);
        assert!(b.presented("system-rail").is_some() && b.presented("system-strip").is_none());
        let narrow = draw(rail_scene, 640.0);
        assert!(narrow.presented("system-strip").is_some(), "too narrow for the rail");
        let ports = draw(ports_scene, 1300.0);
        assert!(ports.presented("port-3820-TCP-8000").is_some());
        assert!(
            ports.presented("port-open-1077-5353").is_none(),
            "UDP has no page to open"
        );
    }
}
