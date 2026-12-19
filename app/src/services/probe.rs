//! What the status bar and tab titles show, sampled on a background thread so the UI never
//! waits on `ps`, `lsof` or `git`: each shell's folder, foreground program, SSH host and git
//! state, and the machine's CPU, memory, battery, clock and IP addresses.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use rune::Waker;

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
    /// The host the foreground `ssh` connects to.
    pub ssh: Option<String>,
    pub git: Option<Git>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Git {
    pub branch: String,
    /// Whether the work tree has uncommitted changes.
    pub dirty: bool,
    /// Tracked files with changes, staged or not.
    pub changed: u32,
    /// Files git does not track yet.
    pub untracked: u32,
    /// The work tree's top folder.
    pub root: PathBuf,
    /// The repository's name: its main work tree's folder, shared by its linked worktrees.
    pub repo: String,
    /// The linked worktree's name, when the folder is in one rather than the main work tree.
    pub worktree: Option<String>,
    /// Commits ahead of and behind the upstream branch; `None` without an upstream.
    pub ahead_behind: Option<(u32, u32)>,
    /// The branch's pull request, as `gh` last reported it.
    pub pr: Option<crate::pr::Pr>,
}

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
    /// Each running container that publishes ports, by name, with those ports.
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
const HOT_FOR: Duration = Duration::from_secs(10);

/// What the probe keeps between samples: the network counters for a rate, and how long the CPU
/// has been hot.
#[derive(Default)]
struct Meter {
    nets: Option<sysinfo::Networks>,
    /// The counters last read, and when.
    last: Option<(u64, u64, std::time::Instant)>,
    hot_since: Option<std::time::Instant>,
}

impl Meter {
    /// Adds the CPU's heat to `system`, and the network rate when `rate` (the bar shows it);
    /// without it no interface counter is read.
    fn fill(&mut self, system: &mut System, rate: bool) {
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

/// The machine's IPv4 addresses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Network {
    /// The address on the local network.
    pub local: Option<String>,
    /// The Tailscale address, while Tailscale is connected.
    pub tailscale: Option<String>,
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

/// What the probe keeps between samples so that most of them start no program.
#[derive(Default)]
struct Sampler {
    /// Read in process for the CPU and each shell's folder and command line.
    sys: Option<sysinfo::System>,
    meter: Meter,
    prs: crate::pr::Prs,
    /// The readings that need a program, and when they were taken.
    slow: Option<(std::time::Instant, System)>,
    /// The IP addresses, and when they were read: again when the network changes, or after
    /// [`ADDRESSES`].
    network: Option<(std::time::Instant, Network)>,
    /// The startup disk's free and total bytes, and when they were read.
    disk: Option<(std::time::Instant, Option<(u64, u64)>)>,
    /// Installed memory, which does not change while the app runs.
    memsize: Option<u64>,
    /// Each folder's git state, and when it was read.
    gits: BTreeMap<PathBuf, (std::time::Instant, Option<Git>)>,
    /// The work trees watched for changes, so their git state is read again when one comes
    /// rather than on a timer.
    trees: Trees,
    /// Each shell's folder and foreground program in the last sample: when either changes,
    /// the folder's git state is read again.
    seen: BTreeMap<u32, (Option<PathBuf>, Option<u32>)>,
}

impl Sampler {
    /// Forgets the readings that need a program and every git state, so the next sample takes
    /// them again.
    fn stale(&mut self) {
        self.slow = None;
        self.disk = None;
        self.network = None;
        self.gits.clear();
    }

    /// One report. While hidden only the shells' places are read, and the machine's readings
    /// stay those of `last`.
    fn sample(&mut self, pids: &[u32], mode: Mode, rate: bool, last: Option<&Report>) -> Report {
        let now = std::time::Instant::now();
        if mode == Mode::Hidden {
            return Report {
                system: last.map(|r| r.system.clone()).unwrap_or_default(),
                places: self.places(pids, now, mode),
            };
        }
        let every = SLOW * mode.stretch();
        if self
            .slow
            .as_ref()
            .is_none_or(|(at, _)| now.duration_since(*at) >= every)
        {
            if self.memsize.is_none() {
                self.memsize = run("sysctl", &["-n", "hw.memsize"]).and_then(|s| s.trim().parse::<u64>().ok());
            }
            self.slow = Some((now, slow(self.memsize)));
        }
        if self.disk.as_ref().is_none_or(|(at, _)| now.duration_since(*at) >= DISK) {
            self.disk = Some((now, disk()));
        }
        if self
            .network
            .as_ref()
            .is_none_or(|(at, _)| now.duration_since(*at) >= ADDRESSES)
        {
            self.network = Some((now, network()));
        }
        let mut system = self.slow.as_ref().map(|(_, s)| s.clone()).unwrap_or_default();
        system.network = self.network.as_ref().map(|(_, n)| n.clone()).unwrap_or_default();
        system.disk = self.disk.and_then(|(_, d)| d);
        if self.sys.is_none() {
            self.sys = sysinfo::System::new().ok();
        }
        system.cpu = self.sys.as_mut().map(|sys| {
            sys.refresh_cpu_usage();
            sys.global_cpu_usage().round().clamp(0.0, 100.0) as u8
        });
        let local = chrono::Local::now();
        system.clock = local.format("%H:%M").to_string();
        system.date = short_date(&local);
        self.meter.fill(&mut system, rate);
        Report {
            system,
            places: self.places(pids, now, mode),
        }
    }

    fn places(&mut self, shells: &[u32], now: std::time::Instant, mode: Mode) -> BTreeMap<u32, Place> {
        self.seen.retain(|pid, _| shells.contains(pid));
        if shells.is_empty() {
            return BTreeMap::new();
        }
        let foreground = foreground(shells);
        let programs: BTreeSet<u32> = foreground
            .iter()
            .filter(|(pid, fg)| pid != fg)
            .map(|(_, fg)| *fg)
            .collect();
        let wanted: Vec<sysinfo::Pid> = shells
            .iter()
            .chain(&programs)
            .map(|p| sysinfo::Pid::from_u32(*p))
            .collect();
        let Some(sys) = self.sys.as_mut() else {
            return BTreeMap::new();
        };
        sys.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&wanted),
            true,
            sysinfo::ProcessRefreshKind::nothing()
                .with_cwd(sysinfo::UpdateKind::Always)
                .with_cmd(sysinfo::UpdateKind::Always),
        );
        let process = |pid: u32| sys.process(sysinfo::Pid::from_u32(pid));
        let args: BTreeMap<u32, String> = programs
            .iter()
            .filter_map(|pid| {
                let cmd = process(*pid)?.cmd();
                let line = cmd.iter().map(|a| a.to_string_lossy()).collect::<Vec<_>>().join(" ");
                (!line.is_empty()).then_some((*pid, line))
            })
            .collect();
        let cwds: BTreeMap<u32, PathBuf> = shells
            .iter()
            .filter_map(|pid| Some((*pid, process(*pid)?.cwd()?.to_path_buf())))
            .collect();
        // A shell that moved or whose program changed (a `git commit` that ended) reads its
        // folder's git state again; otherwise it is kept for a while.
        for pid in shells {
            let state = (cwds.get(pid).cloned(), foreground.get(pid).copied());
            if self.seen.get(pid) != Some(&state) {
                if let Some(cwd) = &state.0 {
                    self.gits.remove(cwd);
                }
                self.seen.insert(*pid, state);
            }
        }
        // While hidden a folder's git state is kept however old it is or whatever changed in
        // it, and one the shell moved to waits until the window shows.
        let hidden = mode == Mode::Hidden;
        let (git_dirs, edited) = if hidden {
            (BTreeSet::new(), BTreeSet::new())
        } else {
            self.trees.take()
        };
        let (git_for, edited_for) = (GIT_FOR * mode.stretch(), GIT_EDITED_FOR * mode.stretch());
        let trees = &self.trees;
        self.gits.retain(|dir, (at, git)| {
            let age = now.duration_since(*at);
            let root = git.as_ref().map(|g| g.root.as_path()).filter(|r| trees.watches(r));
            let fresh = hidden
                || match root {
                    // A watched work tree: read again when its `.git` changed (a commit, a
                    // checkout, a fetch), soon after one of its files changed, or after a long
                    // while.
                    Some(root) => {
                        !git_dirs.contains(root)
                            && !(edited.contains(root) && age >= edited_for)
                            && age < GIT_WATCHED_FOR
                    }
                    None => age < git_for,
                };
            // An edit not read yet is kept for the next sample.
            if fresh && root.is_some_and(|r| edited.contains(r)) {
                trees.touch(root.into_iter().map(Path::to_path_buf).collect());
            }
            fresh && cwds.values().any(|c| c == dir)
        });
        for cwd in cwds.values().filter(|_| !hidden) {
            if !self.gits.contains_key(cwd) {
                self.gits.insert(cwd.clone(), (now, git_state(cwd)));
            }
        }
        self.trees.follow(
            self.gits
                .values()
                .filter_map(|(_, g)| Some(g.as_ref()?.root.clone()))
                .collect(),
        );
        let branches: Vec<(PathBuf, String)> = self
            .gits
            .values()
            .filter_map(|(_, g)| g.as_ref())
            .map(|g| (g.root.clone(), g.branch.clone()))
            .collect();
        if !hidden {
            self.prs.refresh(&branches);
        }
        shells
            .iter()
            .map(|pid| {
                let command = foreground.get(pid).filter(|fg| *fg != pid).and_then(|fg| args.get(fg));
                let cwd = cwds.get(pid).cloned();
                let git = cwd
                    .as_deref()
                    .and_then(|c| self.gits.get(c))
                    .and_then(|(_, g)| g.clone())
                    .map(|mut g| {
                        g.pr = self.prs.get(&g.root, &g.branch);
                        g
                    });
                let place = Place {
                    git,
                    cwd,
                    program: command.and_then(|c| program(c)),
                    command: command.cloned(),
                    ssh: command.and_then(|c| ssh_host(c)),
                };
                (*pid, place)
            })
            .collect()
    }
}

/// The work trees watched with FSEvents, and those with a change not read yet.
#[derive(Default)]
struct Trees {
    /// `None` once the system refused a watcher: every work tree is then read on a timer.
    watcher: Option<Option<notify::RecommendedWatcher>>,
    watched: BTreeSet<PathBuf>,
    changes: std::sync::Arc<std::sync::Mutex<Changes>>,
}

/// The work trees with a change in `.git`, and with a change to their files, since the last
/// sample; with the trees watched, to tell which one a path is in.
#[derive(Default)]
struct Changes {
    trees: Vec<PathBuf>,
    git_dirs: BTreeSet<PathBuf>,
    edited: BTreeSet<PathBuf>,
}

impl Changes {
    fn note(&mut self, path: &Path) {
        // The deepest tree holding the path: a nested repository's own.
        let Some(root) = self
            .trees
            .iter()
            .filter(|t| path.starts_with(t))
            .max_by_key(|t| t.as_os_str().len())
        else {
            return;
        };
        let set = if path.strip_prefix(root).is_ok_and(|rest| rest.starts_with(".git")) {
            &mut self.git_dirs
        } else {
            &mut self.edited
        };
        if !set.contains(root) {
            set.insert(root.clone());
        }
    }
}

impl Trees {
    fn changes(&self) -> std::sync::MutexGuard<'_, Changes> {
        self.changes.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn watches(&self, root: &Path) -> bool {
        self.watched.contains(root)
    }

    /// The trees whose `.git` changed and those whose files changed, since the last take.
    fn take(&self) -> (BTreeSet<PathBuf>, BTreeSet<PathBuf>) {
        let mut changes = self.changes();
        (
            std::mem::take(&mut changes.git_dirs),
            std::mem::take(&mut changes.edited),
        )
    }

    /// Puts back edits that weren't read yet.
    fn touch(&self, roots: Vec<PathBuf>) {
        self.changes().edited.extend(roots);
    }

    /// Watches exactly these work trees from now on.
    fn follow(&mut self, roots: BTreeSet<PathBuf>) {
        use notify::Watcher;
        if roots == self.watched {
            return;
        }
        let changes = self.changes.clone();
        let watcher = self.watcher.get_or_insert_with(|| {
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if let Ok(event) = event {
                    let mut changes = changes.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    for path in &event.paths {
                        changes.note(path);
                    }
                }
            })
            .ok()
        });
        let Some(watcher) = watcher else { return };
        for gone in self.watched.difference(&roots) {
            let _ = watcher.unwatch(gone);
        }
        let mut watched = BTreeSet::new();
        for root in roots {
            if self.watched.contains(&root) || watcher.watch(&root, notify::RecursiveMode::Recursive).is_ok() {
                watched.insert(root);
            }
        }
        self.changes().trees = watched.iter().cloned().collect();
        self.watched = watched;
    }
}

/// The folder's git state, from `git status` and `git rev-parse`. Neither writes to the
/// repository (`--no-optional-locks` keeps `status` from refreshing the index), so reading it
/// does not count as a change to its watched work tree.
fn git_state(cwd: &Path) -> Option<Git> {
    let dir = cwd.to_str()?;
    let status = run(
        "git",
        &["--no-optional-locks", "-C", dir, "status", "--porcelain=v2", "--branch"],
    )?;
    let dirs = run(
        "git",
        &[
            "-C",
            dir,
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-dir",
            "--git-common-dir",
        ],
    )?;
    git(&status, &dirs)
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

/// The readings that need a program but the addresses; `memsize` is the installed memory.
fn slow(memsize: Option<u64>) -> System {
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
fn disk() -> Option<(u64, u64)> {
    sysinfo::Disks::new_with_refreshed_list().ok().and_then(|disks| {
        disks
            .iter()
            .find(|d| d.mount_point() == Path::new("/"))
            .map(|d| (d.available_space(), d.total_space()))
    })
}

/// Where the Tailscale CLI may be: on the path, or inside the Mac app.
const TAILSCALE: &[&str] = &["tailscale", "/Applications/Tailscale.app/Contents/MacOS/Tailscale"];

/// The local and Tailscale addresses. Tailscale's comes from its CLI when installed (it fails
/// while disconnected), otherwise from a `utun` interface in its 100.64.0.0/10 range.
fn network() -> Network {
    let ifconfig = run("ifconfig", &[]).unwrap_or_default();
    let (local, tunnel) = addresses(&ifconfig);
    let cli = TAILSCALE
        .iter()
        .find_map(|cli| run(cli, &["ip", "-4"]))
        .and_then(|out| out.lines().next().map(|l| l.trim().to_string()))
        .filter(|ip| tailnet(ip));
    Network {
        local,
        tailscale: cli.or(tunnel),
    }
}

/// From `ifconfig` output: the first IPv4 address of an `en` interface, and the first of a
/// `utun` interface in Tailscale's range.
fn addresses(ifconfig: &str) -> (Option<String>, Option<String>) {
    let (mut local, mut tunnel) = (None, None);
    let mut iface = "";
    for line in ifconfig.lines() {
        if !line.starts_with(char::is_whitespace) {
            iface = line.split(':').next().unwrap_or("");
            continue;
        }
        let Some(ip) = line
            .trim()
            .strip_prefix("inet ")
            .and_then(|r| r.split_whitespace().next())
        else {
            continue;
        };
        if iface.starts_with("en") && local.is_none() && !ip.starts_with("169.254.") {
            local = Some(ip.to_string());
        } else if iface.starts_with("utun") && tunnel.is_none() && tailnet(ip) {
            tunnel = Some(ip.to_string());
        }
    }
    (local, tunnel)
}

/// Whether `ip` is in 100.64.0.0/10, where Tailscale hands out addresses.
fn tailnet(ip: &str) -> bool {
    let mut octets = ip.split('.').map(str::parse::<u8>);
    matches!((octets.next(), octets.next()), (Some(Ok(100)), Some(Ok(b))) if (64..128).contains(&b))
}

/// The program's name from its command line, without its folder or a login shell's dash.
fn program(command: &str) -> Option<String> {
    let first = command.split_whitespace().next()?;
    let name = first.rsplit('/').next()?.trim_start_matches('-');
    (!name.is_empty()).then(|| name.to_string())
}

/// The host an `ssh` command line connects to, without the user.
fn ssh_host(command: &str) -> Option<String> {
    ssh_parts(command).map(|(host, _)| host.to_string())
}

/// An `ssh` command line's host, without the user, and the remote command after it.
fn ssh_parts(command: &str) -> Option<(&str, Vec<&str>)> {
    const WITH_VALUE: &str = "BbcDEeFIiJLlmOoPpQRSWw";
    let mut words = command.split_whitespace();
    if program(words.next()?)? != "ssh" {
        return None;
    }
    while let Some(word) = words.next() {
        match word.strip_prefix('-') {
            Some(flags) => {
                let last = flags.chars().last();
                if flags.len() == 1 && last.is_some_and(|c| WITH_VALUE.contains(c)) {
                    words.next();
                }
            }
            None => return Some((word.rsplit('@').next()?, words.collect())),
        }
    }
    None
}

/// Subcommands that only say "run what follows", so the title keeps the word after them too.
const RUNNERS: &[&str] = &["run", "exec", "x", "dlx", "compose"];

/// A short title for a command line: the program and its first meaningful argument, as
/// `nvim tab.rs` for `nvim app/src/tab.rs` or `bun run dev`. Options are skipped and paths keep
/// their last part. On SSH it is the remote command the same way, `btop` for `ssh mini btop`,
/// and `None` for a plain login.
pub fn short_command(command: &str) -> Option<String> {
    if let Some((_, remote)) = ssh_parts(command) {
        return (!remote.is_empty()).then(|| short_command(&remote.join(" "))).flatten();
    }
    let mut words = command.split_whitespace();
    let mut title = program(words.next()?)?;
    for arg in words.filter(|w| !w.starts_with('-')) {
        let arg = arg.trim_end_matches('/');
        let arg = arg.rsplit('/').next().unwrap_or(arg);
        if arg.is_empty() {
            continue;
        }
        title.push(' ');
        title.push_str(arg);
        if !RUNNERS.contains(&arg) {
            break;
        }
    }
    Some(title)
}

/// `git status --porcelain=v2 --branch` output as the branch (or short commit when detached)
/// and what changed, with `git rev-parse --show-toplevel --git-dir --git-common-dir` output
/// (absolute paths) for where the work tree is and whether it is a linked worktree.
fn git(status: &str, dirs: &str) -> Option<Git> {
    let mut head = None;
    let mut oid = None;
    let (mut changed, mut untracked) = (0, 0);
    let mut ahead_behind = None;
    for line in status.lines() {
        if let Some(h) = line.strip_prefix("# branch.head ") {
            head = Some(h.to_string());
        } else if let Some(o) = line.strip_prefix("# branch.oid ") {
            oid = Some(o.chars().take(7).collect::<String>());
        } else if let Some(ab) = line.strip_prefix("# branch.ab ") {
            ahead_behind = ahead_behind_of(ab);
        } else if line.starts_with("? ") {
            untracked += 1;
        } else if !line.starts_with('#') && !line.starts_with("! ") && !line.is_empty() {
            changed += 1;
        }
    }
    let branch = match head?.as_str() {
        "(detached)" => oid?,
        h => h.to_string(),
    };
    let mut dirs = dirs.lines().map(Path::new);
    let (root, git_dir, common) = (dirs.next()?, dirs.next()?, dirs.next()?);
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
    let linked = git_dir != common;
    let repo = if linked {
        common.parent().and_then(name)
    } else {
        name(root)
    }
    .unwrap_or_else(|| "/".into());
    Some(Git {
        branch,
        dirty: changed + untracked > 0,
        changed,
        untracked,
        root: root.to_path_buf(),
        repo,
        worktree: if linked { name(git_dir) } else { None },
        ahead_behind,
        pr: None,
    })
}

/// `+2 -1` from `# branch.ab` as (2, 1).
fn ahead_behind_of(ab: &str) -> Option<(u32, u32)> {
    let mut parts = ab.split_whitespace();
    let ahead = parts.next()?.strip_prefix('+')?.parse().ok()?;
    let behind = parts.next()?.strip_prefix('-')?.parse().ok()?;
    Some((ahead, behind))
}

/// The host ports each container publishes, from `docker ps --format '{{.Names}}\t{{.Ports}}'`:
/// `0.0.0.0:5432->5432/tcp, :::5432->5432/tcp` becomes `5432`. Containers that publish none are
/// left out.
fn docker_ports(ps: &str) -> Vec<(String, String)> {
    ps.lines()
        .filter_map(|line| {
            let (name, ports) = line.split_once('\t')?;
            let mut host: Vec<&str> = Vec::new();
            for p in ports.split(", ") {
                let Some((from, _)) = p.split_once("->") else { continue };
                let port = from.rsplit(':').next().unwrap_or(from);
                if !port.is_empty() && !host.contains(&port) {
                    host.push(port);
                }
            }
            (!host.is_empty()).then(|| (name.trim().to_string(), host.join(", ")))
        })
        .collect()
}

/// Active, wired and compressed pages from `vm_stat`, out of `total` bytes installed.
fn memory(vm_stat: &str, total: u64) -> Option<Memory> {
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
fn battery(pmset: &str) -> Option<Battery> {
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

/// `Wed 16 Dec` in the chrome's language.
pub(crate) fn short_date(now: &chrono::DateTime<chrono::Local>) -> String {
    use chrono::Datelike;
    let pick = |list: &str, i: usize| list.split(' ').nth(i).unwrap_or_default().to_string();
    let weekday = pick(
        crate::t!("date.weekdays"),
        now.weekday().num_days_from_monday() as usize,
    );
    let month = pick(crate::t!("date.months"), now.month0() as usize);
    crate::t!("date.short", weekday = weekday, day = now.day(), month = month)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_window_keeps_the_last_readings_and_starts_no_program() {
        let last = Report {
            system: System {
                clock: "09:41".into(),
                cpu: Some(12),
                ..System::default()
            },
            places: BTreeMap::new(),
        };
        let mut sampler = Sampler::default();
        let report = sampler.sample(&[], Mode::Hidden, false, Some(&last));
        assert!(report == last);
        assert!(sampler.slow.is_none() && sampler.sys.is_none());
    }

    #[test]
    fn the_network_rate_is_read_only_while_asked_for() {
        let mut meter = Meter::default();
        let mut system = System::default();
        meter.fill(&mut system, false);
        assert!(meter.nets.is_none() && system.rate.is_none());
        meter.fill(&mut system, true);
        meter.fill(&mut system, false);
        assert!(meter.nets.is_none() && meter.last.is_none());
    }

    #[test]
    fn an_unfocused_window_samples_less_often() {
        assert_eq!(Mode::Active.stretch(), 1);
        assert_eq!(Mode::Unfocused.stretch(), UNFOCUSED);
    }

    #[test]
    fn changes_tell_git_from_edits_in_the_deepest_watched_tree() {
        let mut changes = Changes {
            trees: vec![PathBuf::from("/w/app"), PathBuf::from("/w/app/vendor/lib")],
            ..Changes::default()
        };
        changes.note(Path::new("/w/app/.git/refs/heads/main"));
        changes.note(Path::new("/w/app/src/main.rs"));
        changes.note(Path::new("/w/app/vendor/lib/.git/index"));
        changes.note(Path::new("/elsewhere/file"));
        assert_eq!(
            changes.git_dirs,
            BTreeSet::from([PathBuf::from("/w/app"), PathBuf::from("/w/app/vendor/lib")])
        );
        assert_eq!(changes.edited, BTreeSet::from([PathBuf::from("/w/app")]));
    }

    #[test]
    fn a_tree_with_a_git_change_is_read_again_and_one_with_edits_waits() {
        let trees = Trees::default();
        trees.changes().git_dirs.insert(PathBuf::from("/w/app"));
        trees.touch(vec![PathBuf::from("/w/other")]);
        let (git_dirs, edited) = trees.take();
        assert!(git_dirs.contains(Path::new("/w/app")) && edited.contains(Path::new("/w/other")));
        assert_eq!(trees.take(), (BTreeSet::new(), BTreeSet::new()));
    }

    #[test]
    fn ssh_hosts_skip_options_and_users() {
        assert_eq!(ssh_host("ssh 10.0.4.12").as_deref(), Some("10.0.4.12"));
        assert_eq!(
            ssh_host("/usr/bin/ssh -p 2222 -A deploy@web-1 uptime").as_deref(),
            Some("web-1")
        );
        assert_eq!(
            ssh_host("ssh -i ~/.ssh/id -o BatchMode=yes box").as_deref(),
            Some("box")
        );
        assert_eq!(ssh_host("vim ssh"), None);
    }

    #[test]
    fn short_commands_keep_the_program_and_its_first_argument() {
        let short = |c| short_command(c);
        assert_eq!(short("nvim app/src/tab.rs").as_deref(), Some("nvim tab.rs"));
        assert_eq!(short("/opt/homebrew/bin/bun run dev").as_deref(), Some("bun run dev"));
        assert_eq!(short("cargo test -q --workspace").as_deref(), Some("cargo test"));
        assert_eq!(short("tail -f /var/log/caddy.log").as_deref(), Some("tail caddy.log"));
        assert_eq!(short("docker compose up -d").as_deref(), Some("docker compose up"));
        assert_eq!(short("htop").as_deref(), Some("htop"));
        assert_eq!(short("ssh -p 2222 deploy@mini btop").as_deref(), Some("btop"));
        assert_eq!(short("ssh mini tail -f app.log").as_deref(), Some("tail app.log"));
        assert_eq!(short("ssh mini"), None);
    }

    #[test]
    fn programs_drop_folders_and_login_dashes() {
        assert_eq!(program("/opt/homebrew/bin/nvim notes.md").as_deref(), Some("nvim"));
        assert_eq!(program("-zsh").as_deref(), Some("zsh"));
    }

    #[test]
    fn git_reads_the_branch_and_changes() {
        let main = "/src/app\n/src/app/.git\n/src/app/.git\n";
        let clean = git("# branch.oid 0123456789abcdef\n# branch.head main\n", main).unwrap();
        assert_eq!((clean.branch.as_str(), clean.dirty), ("main", false));
        assert_eq!((clean.repo.as_str(), clean.worktree), ("app", None));
        assert_eq!(clean.root, PathBuf::from("/src/app"));
        let status =
            "# branch.oid 0123456789abcdef\n# branch.head (detached)\n1 .M N... 1 1 1 a b f\n? new.txt\n? b.txt\n";
        let linked = "/src/fix\n/src/app/.git/worktrees/fix\n/src/app/.git\n";
        let detached = git(status, linked).unwrap();
        assert_eq!((detached.branch.as_str(), detached.dirty), ("0123456", true));
        assert_eq!((detached.changed, detached.untracked), (1, 2));
        assert_eq!(
            (detached.repo.as_str(), detached.worktree.as_deref()),
            ("app", Some("fix"))
        );
        assert_eq!(git("", main), None);
        assert_eq!(clean.ahead_behind, None);
        let tracking = git("# branch.oid 0123456\n# branch.head main\n# branch.ab +2 -1\n", main).unwrap();
        assert_eq!(tracking.ahead_behind, Some((2, 1)));
    }

    #[test]
    fn docker_ports_keep_published_host_ports() {
        let ps = "db\t0.0.0.0:5432->5432/tcp, :::5432->5432/tcp\nworker\t\nweb\t0.0.0.0:3000->80/tcp, 0.0.0.0:3001->443/tcp\ncache\t6379/tcp\n";
        assert_eq!(
            docker_ports(ps),
            [
                ("db".to_string(), "5432".to_string()),
                ("web".into(), "3000, 3001".into())
            ]
        );
    }

    #[test]
    fn addresses_come_from_ethernet_and_the_tailnet_tunnel() {
        let ifconfig = "lo0: flags=8049<UP,LOOPBACK> mtu 16384\n\tinet 127.0.0.1 netmask 0xff000000\n\
en0: flags=8863<UP> mtu 1500\n\tinet6 fe80::1%en0 prefixlen 64\n\tinet 192.168.1.23 netmask 0xffffff00 broadcast 192.168.1.255\n\
utun3: flags=8051<UP> mtu 1380\n\tinet 10.8.0.2 --> 10.8.0.1 netmask 0xffffff00\n\
utun4: flags=8051<UP> mtu 1280\n\tinet 100.101.7.42 --> 100.101.7.42 netmask 0xffffffff\n";
        assert_eq!(
            addresses(ifconfig),
            (Some("192.168.1.23".into()), Some("100.101.7.42".into()))
        );
        assert_eq!(addresses("en0: flags\n\tinet 169.254.3.4 netmask\n"), (None, None));
        assert!(tailnet("100.64.0.1") && tailnet("100.127.255.254"));
        assert!(!tailnet("100.128.0.1") && !tailnet("100.63.0.1") && !tailnet("10.0.0.1"));
    }

    #[test]
    fn machine_readings_parse() {
        let vm = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\nPages free: 1.\nPages active: 100.\nPages wired down: 50.\nPages occupied by compressor: 50.\n";
        let ram = memory(vm, 200 * 16384 * 2).unwrap();
        assert_eq!((ram.used, ram.total), (200 * 16384, 400 * 16384));
        let gib = 1u64 << 30;
        let label = |used, total| Memory { used, total }.label();
        assert_eq!(label(gib * 112 / 10, 24 * gib), "11.2/24G");
        assert_eq!(label(gib / 2, gib * 3 / 2), "0.5/1.5G");
        let batt = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=123)\t15%; discharging; 1:02 remaining present: true\n";
        assert_eq!(
            battery(batt),
            Some(Battery {
                percent: 15,
                charging: false
            })
        );
        assert_eq!(battery("Now drawing from 'AC Power'\n"), None);
    }
}
