//! The sampling thread's state between samples.

use super::*;

/// What the probe keeps between samples so that most of them start no program.
#[derive(Default)]
pub(super) struct Sampler {
    /// Read in process for the CPU and each shell's folder and command line.
    pub(super) sys: Option<sysinfo::System>,
    pub(super) meter: Meter,
    pub(super) prs: crate::pr::Prs,
    /// The readings that need a program, and when they were taken.
    pub(super) slow: Option<(std::time::Instant, System)>,
    /// The IP addresses, and when they were read: again when the network changes, or after
    /// [`ADDRESSES`].
    pub(super) network: Option<(std::time::Instant, Network)>,
    /// The startup disk's free and total bytes, and when they were read.
    pub(super) disk: Option<(std::time::Instant, Option<(u64, u64)>)>,
    /// Installed memory, which does not change while the app runs.
    pub(super) memsize: Option<u64>,
    /// Each folder's git state, and when it was read.
    pub(super) gits: BTreeMap<PathBuf, (std::time::Instant, Option<Git>)>,
    /// The work trees watched for changes, so their git state is read again when one comes
    /// rather than on a timer.
    pub(super) trees: Trees,
    /// Each shell's folder and foreground program in the last sample: when either changes,
    /// the folder's git state is read again.
    pub(super) seen: BTreeMap<u32, (Option<PathBuf>, Option<u32>)>,
}

impl Sampler {
    /// Forgets the readings that need a program and every git state, so the next sample takes
    /// them again.
    pub(super) fn stale(&mut self) {
        self.slow = None;
        self.disk = None;
        self.network = None;
        self.gits.clear();
    }

    /// One report. While hidden only the shells' places are read, and the machine's readings
    /// stay those of `last`.
    pub(super) fn sample(&mut self, pids: &[u32], mode: Mode, rate: bool, last: Option<&Report>) -> Report {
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

    pub(super) fn places(&mut self, shells: &[u32], now: std::time::Instant, mode: Mode) -> BTreeMap<u32, Place> {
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
                    process: command
                        .and_then(|_| foreground.get(pid))
                        .and_then(|fg| Process::of(*fg)),
                    ssh: command.and_then(|c| ssh_host(c)),
                };
                (*pid, place)
            })
            .collect()
    }
}
