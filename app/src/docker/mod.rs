//! The Docker panel: a native pane in place of `lazydocker`. Containers are listed by compose
//! project on the left, the selected one's logs (followed, searchable) and details on the right.
//! Everything comes from the `docker` program, so any engine it talks to works: Docker Desktop,
//! OrbStack, Rancher Desktop, Colima or Kiri. A background thread asks it only while the pane
//! shows (see [`poll`]); without the program, or with its engine stopped, the pane says how to
//! install or start one.

pub mod view;
mod worker;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rune::{Key, KeyEvent, Tx};
use serde_json::Value;

use crate::State;
use crate::panes::{PaneKind, Split, Tool};

/// How a container is doing, from `docker ps`'s state and status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Running,
    Healthy,
    Unhealthy,
    /// Running, its health check not yet passed.
    Starting,
    Restarting,
    Paused,
    /// Exited with its code.
    Exited(i32),
    Created,
    Dead,
}

impl Status {
    /// Whether the container's processes run, so it has CPU and memory to show.
    pub fn up(self) -> bool {
        matches!(
            self,
            Status::Running | Status::Healthy | Status::Unhealthy | Status::Starting | Status::Restarting
        )
    }

    /// The word the list shows.
    pub fn word(self) -> String {
        match self {
            Status::Running => "running".into(),
            Status::Healthy => "healthy".into(),
            Status::Unhealthy => "unhealthy".into(),
            Status::Starting => "starting".into(),
            Status::Restarting => "restarting".into(),
            Status::Paused => "paused".into(),
            Status::Exited(0) => "stopped".into(),
            Status::Exited(code) => format!("exited {code}"),
            Status::Created => "created".into(),
            Status::Dead => "dead".into(),
        }
    }
}

/// A published port: what the host listens on, if published, and the container's side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    /// The host side as shown, `8080` or `9000-9001`.
    pub host: Option<String>,
    /// The host port a browser opens.
    pub open: Option<u16>,
    /// The container side, `8080/tcp`.
    pub target: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    pub status: Status,
    /// `docker ps`'s status line, `Up 2 hours (healthy)`.
    pub line: String,
    pub ports: Vec<Port>,
    pub project: Option<String>,
    pub service: Option<String>,
    /// The compose files, as compose labels them.
    pub config: Option<String>,
    /// The compose project's folder.
    pub dir: Option<String>,
}

impl Container {
    /// The name the list shows: the compose service, else the container's name.
    pub fn label(&self) -> &str {
        self.service.as_deref().unwrap_or(&self.name)
    }

    pub fn short_id(&self) -> &str {
        &self.id[..self.id.len().min(12)]
    }
}

/// CPU in percent and memory in bytes, from `docker stats`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Stats {
    pub cpu: f32,
    pub mem: u64,
    pub limit: u64,
}

/// What `docker inspect` adds for the selected container.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Detail {
    pub id: String,
    pub env: usize,
    pub mounts: Vec<String>,
    pub started: Option<String>,
}

/// One line of `docker ps --format json`.
pub fn parse_container(line: &str) -> Option<Container> {
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let labels = labels(&s("Labels"));
    let label = |k: &str| labels.get(k).filter(|v| !v.is_empty()).cloned();
    let line = s("Status");
    Some(Container {
        id: s("ID"),
        name: s("Names").split(',').next().unwrap_or_default().to_string(),
        image: s("Image"),
        status: status(&s("State"), &line, &s("HealthStatus")),
        ports: ports(&s("Ports")),
        project: label("com.docker.compose.project"),
        service: label("com.docker.compose.service"),
        config: label("com.docker.compose.project.config_files"),
        dir: label("com.docker.compose.project.working_dir"),
        line,
    })
    .filter(|c| !c.id.is_empty())
}

pub fn parse_ps(out: &str) -> Vec<Container> {
    out.lines().filter_map(parse_container).collect()
}

/// `docker ps`'s labels, `a=b,c=d`. A value may hold commas itself (compose lists its files
/// that way), so a piece without `=` belongs to the value before it.
pub fn labels(s: &str) -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    let mut last: Option<String> = None;
    for piece in s.split(',') {
        match piece.split_once('=') {
            Some((k, v)) if !k.contains(' ') && !k.is_empty() => {
                out.insert(k.to_string(), v.to_string());
                last = Some(k.to_string());
            }
            _ => {
                if let Some(v) = last.as_ref().and_then(|k| out.get_mut(k)) {
                    v.push(',');
                    v.push_str(piece);
                }
            }
        }
    }
    out
}

fn status(state: &str, line: &str, health: &str) -> Status {
    let has = |w: &str| line.contains(w) || health == w.trim_matches(|c| c == '(' || c == ')');
    match state {
        "running" if has("(unhealthy)") => Status::Unhealthy,
        "running" if has("(healthy)") => Status::Healthy,
        "running" if line.contains("health: starting") || health == "starting" => Status::Starting,
        "running" => Status::Running,
        "restarting" => Status::Restarting,
        "paused" => Status::Paused,
        "exited" => Status::Exited(
            line.split_once('(')
                .and_then(|(_, r)| r.split_once(')'))
                .and_then(|(n, _)| n.trim().parse().ok())
                .unwrap_or(0),
        ),
        "dead" => Status::Dead,
        _ => Status::Created,
    }
}

/// `0.0.0.0:8080->8080/tcp, :::8080->8080/tcp, 9229/tcp`: one entry per port, the IPv6 twin of
/// an IPv4 mapping left out.
pub fn ports(s: &str) -> Vec<Port> {
    let mut out: Vec<Port> = Vec::new();
    for part in s.split(", ").map(str::trim).filter(|p| !p.is_empty()) {
        let port = match part.split_once("->") {
            Some((host, target)) => {
                let host = host.rsplit_once(':').map_or(host, |(_, p)| p).to_string();
                let open = host.split('-').next().and_then(|p| p.parse().ok());
                Port {
                    host: Some(host),
                    open,
                    target: target.to_string(),
                }
            }
            None => Port {
                host: None,
                open: None,
                target: part.to_string(),
            },
        };
        if !out.contains(&port) {
            out.push(port);
        }
    }
    out
}

/// `docker stats --no-stream --format json`, by container name.
pub fn parse_stats(out: &str) -> HashMap<String, Stats> {
    let mut map = HashMap::new();
    for line in out.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default();
        let cpu = s("CPUPerc").trim_end_matches('%').parse().unwrap_or(0.0);
        let (mem, limit) = s("MemUsage").split_once('/').unwrap_or((s("MemUsage"), ""));
        let stats = Stats {
            cpu,
            mem: bytes(mem).unwrap_or(0),
            limit: bytes(limit).unwrap_or(0),
        };
        let name = s("Name");
        if !name.is_empty() {
            map.insert(name.to_string(), stats);
        }
    }
    map
}

/// `184MiB`, `1.2GiB`, `512kB` in bytes.
pub fn bytes(s: &str) -> Option<u64> {
    let s = s.trim();
    let at = s.find(|c: char| c.is_ascii_alphabetic())?;
    let (n, unit) = s.split_at(at);
    let n: f64 = n.trim().parse().ok()?;
    let k = match unit {
        "B" => 1.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        "KiB" => 1024.0,
        "MiB" => 1024.0 * 1024.0,
        "GiB" => 1024.0 * 1024.0 * 1024.0,
        "TiB" => 1024.0f64.powi(4),
        _ => return None,
    };
    Some((n * k) as u64)
}

/// `docker inspect <id>`: the environment's size and the mounts.
pub fn parse_inspect(out: &str, home: Option<&Path>) -> Option<Detail> {
    let v: Value = serde_json::from_str(out).ok()?;
    let c = v.as_array()?.first()?;
    let env = c.pointer("/Config/Env").and_then(Value::as_array).map_or(0, Vec::len);
    let tilde = |p: &str| match home.and_then(|h| Path::new(p).strip_prefix(h).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => p.to_string(),
    };
    let mounts = c
        .get("Mounts")
        .and_then(Value::as_array)
        .map(|ms| {
            ms.iter()
                .map(|m| {
                    let s = |k: &str| m.get(k).and_then(Value::as_str).unwrap_or_default();
                    match s("Type") {
                        "volume" => format!("{} → {} (volume)", s("Name"), s("Destination")),
                        _ => format!("{} → {}", tilde(s("Source")), s("Destination")),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Detail {
        id: c.get("Id").and_then(Value::as_str).unwrap_or_default().to_string(),
        env,
        mounts,
        started: c
            .pointer("/State/StartedAt")
            .and_then(Value::as_str)
            .map(|s| s.chars().take(19).collect::<String>().replace('T', " ")),
    })
}

/// A compose project's containers, or those outside any project.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub project: Option<String>,
    pub config: Option<String>,
    /// The project belongs to the folder the tab's shell is in.
    pub here: bool,
    /// Indices into the containers, by name.
    pub items: Vec<usize>,
}

/// The containers by compose project: the projects of `here` first, then the others by name,
/// then "No project".
pub fn groups(cs: &[Container], here: Option<&Path>) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    for (i, c) in cs.iter().enumerate() {
        match out.iter_mut().find(|g| g.project == c.project) {
            Some(g) => g.items.push(i),
            None => out.push(Group {
                project: c.project.clone(),
                config: c.config.clone(),
                here: c.project.is_some()
                    && c.dir
                        .as_deref()
                        .zip(here)
                        .is_some_and(|(d, h)| h.starts_with(Path::new(d))),
                items: vec![i],
            }),
        }
    }
    for g in &mut out {
        g.items.sort_by(|&a, &b| cs[a].label().cmp(cs[b].label()));
    }
    out.sort_by(|a, b| (!a.here, a.project.is_none(), &a.project).cmp(&(!b.here, b.project.is_none(), &b.project)));
    out
}

/// An engine `docker` can talk to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runtime {
    DockerDesktop,
    Kiri,
    OrbStack,
    Rancher,
    Colima,
}

impl Runtime {
    /// The ones offered to install, in alphabetical order.
    pub const INSTALL: [Runtime; 4] = [
        Runtime::DockerDesktop,
        Runtime::Kiri,
        Runtime::OrbStack,
        Runtime::Rancher,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Runtime::DockerDesktop => "Docker Desktop",
            Runtime::Kiri => "Kiri",
            Runtime::OrbStack => "OrbStack",
            Runtime::Rancher => "Rancher Desktop",
            Runtime::Colima => "Colima",
        }
    }

    /// The application's name for `open -a`; Colima has none.
    pub fn app(self) -> Option<&'static str> {
        match self {
            Runtime::DockerDesktop => Some("Docker"),
            Runtime::Kiri => Some("Kiri"),
            Runtime::OrbStack => Some("OrbStack"),
            Runtime::Rancher => Some("Rancher Desktop"),
            Runtime::Colima => None,
        }
    }

    pub fn install(self) -> &'static str {
        match self {
            Runtime::DockerDesktop => "brew install --cask docker",
            Runtime::Kiri => "brew install kiri",
            Runtime::OrbStack => "brew install --cask orbstack",
            Runtime::Rancher => "brew install --cask rancher",
            Runtime::Colima => "brew install colima docker",
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            Runtime::DockerDesktop => "Docker's own app",
            Runtime::Kiri => "Beta, macOS 12.3 or later; brings its own docker",
            Runtime::OrbStack => "Light and fast, for Apple silicon and Intel",
            Runtime::Rancher => "Open source, with Kubernetes",
            Runtime::Colima => "Open source, from the command line",
        }
    }

    /// The command that starts it.
    pub fn start(self) -> String {
        match self.app() {
            Some(app) => format!("open -a '{app}'"),
            None => "colima start".into(),
        }
    }
}

/// The engine behind the docker context: from the context's name and endpoint, else the one
/// app installed, when only one is.
pub fn runtime(context: &str, host: &str, installed: &[Runtime]) -> Option<Runtime> {
    let s = format!("{context} {host}").to_lowercase();
    let by_name = [
        ("orbstack", Runtime::OrbStack),
        ("kiri", Runtime::Kiri),
        ("colima", Runtime::Colima),
        ("rancher", Runtime::Rancher),
        (".rd/", Runtime::Rancher),
        ("desktop-linux", Runtime::DockerDesktop),
        ("docker.raw.sock", Runtime::DockerDesktop),
        ("/.docker/run/", Runtime::DockerDesktop),
    ];
    by_name
        .iter()
        .find(|(k, _)| s.contains(k))
        .map(|(_, r)| *r)
        .or(match installed {
            [one] => Some(*one),
            _ => None,
        })
}

/// What `docker` and its engine said.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Probe {
    pub cli: bool,
    pub context: String,
    pub host: String,
    /// The engine answered.
    pub server: bool,
    pub installed: Vec<Runtime>,
}

/// Where the panel is.
#[derive(Debug, Clone, PartialEq)]
pub enum Engine {
    /// No `docker` program.
    Missing,
    /// `docker` is there but nothing answers.
    Stopped {
        runtime: Option<Runtime>,
        host: String,
    },
    Ready {
        context: String,
    },
}

pub fn engine(p: &Probe) -> Engine {
    match p {
        Probe { cli: false, .. } => Engine::Missing,
        Probe { server: false, .. } => Engine::Stopped {
            runtime: runtime(&p.context, &p.host, &p.installed),
            host: p.host.clone(),
        },
        _ => Engine::Ready {
            context: p.context.clone(),
        },
    }
}

/// The right half's view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Pane {
    #[default]
    Logs,
    Details,
}

/// A question waiting for Return.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirm {
    Remove { id: String, name: String },
    Down { project: String },
}

/// A docker command the panel runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Start(String),
    Stop(String),
    Restart(String),
    Remove(String),
    Up {
        project: String,
        config: Option<String>,
        dir: Option<String>,
    },
    Down(String),
}

impl Op {
    pub fn args(&self) -> Vec<String> {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        match self {
            Op::Start(id) => v(&["start", id]),
            Op::Stop(id) => v(&["stop", id]),
            Op::Restart(id) => v(&["restart", id]),
            Op::Remove(id) => v(&["rm", "-f", id]),
            Op::Down(p) => v(&["compose", "-p", p, "down"]),
            Op::Up { project, config, dir } => {
                let mut a = v(&["compose", "-p", project]);
                for f in config.iter().flat_map(|c| c.split(',')) {
                    a.extend(["-f".to_string(), f.to_string()]);
                }
                if let Some(d) = dir {
                    a.extend(["--project-directory".to_string(), d.clone()]);
                }
                a.extend(["up".to_string(), "-d".to_string()]);
                a
            }
        }
    }

    /// What the footer says while it runs.
    pub fn doing(&self) -> String {
        match self {
            Op::Start(_) => "Starting…".into(),
            Op::Stop(_) => "Stopping…".into(),
            Op::Restart(_) => "Restarting…".into(),
            Op::Remove(_) => "Removing…".into(),
            Op::Up { project, .. } => format!("Starting {project}…"),
            Op::Down(p) => format!("Taking {p} down…"),
        }
    }
}

/// Log lines kept for the selected container.
pub const LOG_LINES: usize = 5000;

/// What the panel shows and the threads that feed it.
#[derive(Default)]
pub struct Docker {
    pub engine: Option<Engine>,
    pub containers: Vec<Container>,
    pub stats: HashMap<String, Stats>,
    pub detail: Option<Detail>,
    /// The selected container's id.
    pub selected: Option<String>,
    pub pane: Pane,
    pub logs: Vec<String>,
    /// The lines that match the search, as indices into `logs`.
    pub shown: Vec<usize>,
    pub search: String,
    pub searching: bool,
    /// The logs keep to their end; scrolling up stops it.
    pub following: bool,
    pub confirm: Option<Confirm>,
    /// What the footer says: an action under way or what it answered.
    pub note: Option<String>,
    /// The folder of the tab's shell, for "this folder".
    pub here: Option<PathBuf>,
    /// Lines dropped from the front of `logs`, so each line keeps one number.
    pub dropped: u64,
    /// Counts selections, so a new container's lines never reuse the last one's rows.
    pub generation: u64,
    worker: Option<worker::Worker>,
    tail: Option<worker::Tail>,
}

impl Docker {
    pub fn groups(&self) -> Vec<Group> {
        groups(&self.containers, self.here.as_deref())
    }

    /// The containers in the order the list shows them.
    pub fn order(&self) -> Vec<usize> {
        self.groups().into_iter().flat_map(|g| g.items).collect()
    }

    pub fn current(&self) -> Option<&Container> {
        let id = self.selected.as_deref()?;
        self.containers.iter().find(|c| c.id == id)
    }

    pub fn stats_of(&self, c: &Container) -> Option<Stats> {
        self.stats.get(&c.name).copied().filter(|_| c.status.up())
    }

    /// Takes a new list: keeps the selection if the container is still there, else picks the
    /// first.
    pub fn set_containers(&mut self, cs: Vec<Container>) {
        self.containers = cs;
        let kept = self
            .selected
            .as_deref()
            .is_some_and(|id| self.containers.iter().any(|c| c.id == id));
        if !kept {
            let first = self.order().first().map(|&i| self.containers[i].id.clone());
            self.select(first);
        }
    }

    fn select(&mut self, id: Option<String>) {
        if self.selected != id {
            self.selected = id;
            self.logs.clear();
            self.shown.clear();
            self.detail = None;
            self.following = true;
            self.dropped = 0;
            self.generation += 1;
        }
    }

    pub fn step(&mut self, by: isize) {
        let order = self.order();
        if order.is_empty() {
            return;
        }
        let at = self
            .selected
            .as_deref()
            .and_then(|id| order.iter().position(|&i| self.containers[i].id == id));
        let next = match at {
            Some(i) => (i as isize + by).clamp(0, order.len() as isize - 1) as usize,
            None => 0,
        };
        self.select(Some(self.containers[order[next]].id.clone()));
    }

    pub fn click(&mut self, id: &str) {
        self.select(Some(id.to_string()));
    }

    /// Adds log lines, dropping the oldest past [`LOG_LINES`].
    pub fn push_logs(&mut self, lines: impl IntoIterator<Item = String>) {
        self.logs.extend(lines);
        if self.logs.len() > LOG_LINES {
            let extra = self.logs.len() - LOG_LINES;
            self.logs.drain(..extra);
            self.dropped += extra as u64;
        }
        self.refilter();
    }

    pub fn refilter(&mut self) {
        let needle = self.search.to_lowercase();
        self.shown = self
            .logs
            .iter()
            .enumerate()
            .filter(|(_, l)| needle.is_empty() || l.to_lowercase().contains(&needle))
            .map(|(i, _)| i)
            .collect();
    }

    /// The operation Return runs on the open question.
    pub fn confirmed(&mut self) -> Option<Op> {
        Some(match self.confirm.take()? {
            Confirm::Remove { id, .. } => Op::Remove(id),
            Confirm::Down { project } => Op::Down(project),
        })
    }

    /// `s`: start a container that is not running, stop one that is.
    pub fn toggle_op(&self) -> Option<Op> {
        let c = self.current()?;
        Some(if c.status.up() || c.status == Status::Paused {
            Op::Stop(c.id.clone())
        } else {
            Op::Start(c.id.clone())
        })
    }

    pub fn up_op(&self) -> Option<Op> {
        let c = self.current()?;
        Some(Op::Up {
            project: c.project.clone()?,
            config: c.config.clone(),
            dir: c.dir.clone(),
        })
    }

    fn run(&mut self, op: Op) {
        self.note = Some(op.doing());
        if let Some(w) = &self.worker {
            w.run(op);
        }
    }

    fn check_again(&mut self) {
        if let Some(w) = &self.worker {
            w.refresh();
        }
    }
}

/// Whether the active tab shows a docker pane: the only time the threads run.
pub fn visible(s: &State) -> bool {
    let tab = &s.tabs[s.active];
    let kind = PaneKind::Tool(Tool::Docker);
    let (rects, _) = tab.layout.layout([0.0, 0.0, 1000.0, 1000.0]);
    rects
        .iter()
        .any(|(id, _)| tab.pane(*id).is_some_and(|p| p.kind == kind))
}

/// Starts or stops the threads as the pane shows or hides, and takes in what they found; true
/// when there is something new to draw.
pub fn poll(s: &mut State) -> bool {
    let show = s.probing && s.wake.is_some() && visible(s);
    let d = &mut s.docker;
    let mut changed = false;
    match (&d.worker, show) {
        (None, true) => {
            if let Some(wake) = &s.wake {
                d.worker = worker::Worker::start(wake.clone()).ok();
                d.here = s.tabs[s.active]
                    .panes
                    .iter()
                    .filter(|p| p.kind == PaneKind::Shell)
                    .find_map(|p| p.cwd().map(Path::to_path_buf));
            }
        }
        (Some(_), false) => {
            d.worker = None;
            d.tail = None;
            return false;
        }
        _ => {}
    }
    let Some(w) = &d.worker else { return false };
    for news in w.news() {
        changed = true;
        match news {
            worker::News::Engine(e) => {
                if !matches!(e, Engine::Ready { .. }) {
                    d.containers.clear();
                    d.stats.clear();
                }
                d.engine = Some(e);
            }
            worker::News::Containers(cs) => d.set_containers(cs),
            worker::News::Stats(st) => d.stats = st,
            worker::News::Detail(det) => d.detail = Some(det),
            worker::News::Done(Ok(())) => d.note = None,
            worker::News::Done(Err(e)) => d.note = Some(e),
        }
    }
    // The selected container's logs and details follow the selection.
    let want = d
        .selected
        .clone()
        .filter(|_| matches!(d.engine, Some(Engine::Ready { .. })));
    if d.tail.as_ref().map(|t| &t.id) != want.as_ref() {
        d.tail = want.as_ref().and_then(|id| {
            s.wake
                .clone()
                .and_then(|wake| worker::Tail::start(id.clone(), wake).ok())
        });
        if let (Some(id), Some(w)) = (&want, &d.worker) {
            w.inspect(id.clone());
        }
    }
    if let Some(lines) = d.tail.as_ref().map(worker::Tail::lines)
        && !lines.is_empty()
    {
        d.push_logs(lines);
        changed = true;
    }
    changed
}

/// Whether the focused pane is the docker panel, which takes the keys.
pub fn focused(s: &State) -> bool {
    s.tabs[s.active].focused().kind == PaneKind::Tool(Tool::Docker)
}

/// The login shell's command line for `script`.
fn login(script: String) -> Vec<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    vec![shell, "-lc".into(), script]
}

/// Runs `script` in a new pane under the panel, leaving a shell when it ends.
pub fn run_in_pane(s: &mut State, script: &str) {
    let argv = login(format!("{script}; exec \"$SHELL\" -l"));
    s.tabs[s.active].split_running(argv, Split::Down, s.wake.as_ref());
    s.watch();
}

/// Opens a shell in the selected container in a new pane.
pub fn shell(s: &mut State) {
    let Some(c) = s.docker.current().filter(|c| c.status.up()) else {
        return;
    };
    let argv = login(format!("exec docker exec -it {} sh", c.id));
    s.tabs[s.active].split_running(argv, Split::Down, s.wake.as_ref());
    s.watch();
}

/// Starts the engine: an app with `open -a`, Colima in a pane.
pub fn start_engine(s: &mut State, r: Runtime) {
    match r.app() {
        Some(app) => {
            let app = app.to_string();
            std::thread::spawn(move || {
                let _ = std::process::Command::new("open").args(["-a", &app]).status();
            });
            s.docker.note = Some(format!("Starting {}…", r.name()));
        }
        None => run_in_pane(s, &r.start()),
    }
}

/// Opens the selected container's first published port in the browser.
fn open_port(d: &Docker, tx: &mut Tx) {
    if let Some(port) = d.current().and_then(|c| c.ports.iter().find_map(|p| p.open)) {
        let _ = tx.open_url(&format!("http://localhost:{port}"));
    }
}

pub fn act(s: &mut State, op: Option<Op>) {
    if let Some(op) = op {
        s.docker.run(op);
    }
}

/// A key in the focused panel. In the list: j/k or ↑/↓ select, `s` starts or stops, `r`
/// restarts, Return opens a shell, `l` and `i` switch between logs and details, `/` searches
/// the logs, `o` opens the first port, `U` and `D` bring the compose project up and down,
/// `x` removes (`D` and `x` ask first). Without an engine, `r` checks again and Return starts
/// it. Other ⌘ shortcuts pass on.
pub fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let d = &mut s.docker;
    if d.confirm.is_some() {
        match ev.key {
            Key::Enter => {
                let op = d.confirmed();
                act(s, op);
            }
            Key::Escape => d.confirm = None,
            _ if ev.mods.cmd => return false,
            _ => {}
        }
        return true;
    }
    if d.searching {
        match &ev.key {
            _ if ev.mods.cmd || ev.mods.ctrl => return false,
            Key::Escape => {
                d.search.clear();
                d.searching = false;
                d.refilter();
            }
            Key::Enter => d.searching = false,
            Key::Backspace => {
                d.search.pop();
                d.refilter();
            }
            Key::Text(t) => {
                d.search.extend(t.chars().filter(|c| !c.is_control()));
                d.refilter();
            }
            _ => {}
        }
        return true;
    }
    let ready = matches!(d.engine, Some(Engine::Ready { .. }));
    if !ready {
        match (&ev.key, &d.engine) {
            (_, _) if ev.mods.cmd || ev.mods.ctrl => return false,
            (Key::Text(t), _) if t == "r" => d.check_again(),
            (Key::Enter, Some(Engine::Stopped { runtime: Some(r), .. })) => {
                let r = *r;
                start_engine(s, r);
            }
            _ => return false,
        }
        return true;
    }
    match &ev.key {
        Key::Backspace if ev.mods.cmd => ask_remove(d),
        _ if ev.mods.cmd || ev.mods.ctrl => return false,
        Key::Up => d.step(-1),
        Key::Down => d.step(1),
        Key::Enter => shell(s),
        Key::Escape if !d.search.is_empty() => {
            d.search.clear();
            d.refilter();
        }
        Key::Tab => {
            d.pane = match d.pane {
                Pane::Logs => Pane::Details,
                Pane::Details => Pane::Logs,
            }
        }
        Key::Text(t) => match t.as_str() {
            "j" => d.step(1),
            "k" => d.step(-1),
            "s" => {
                let op = d.toggle_op();
                act(s, op);
            }
            "r" => {
                let op = d.current().map(|c| Op::Restart(c.id.clone()));
                act(s, op);
            }
            "U" => {
                let op = d.up_op();
                act(s, op);
            }
            "D" => {
                d.confirm = d
                    .current()
                    .and_then(|c| c.project.clone())
                    .map(|project| Confirm::Down { project });
            }
            "x" => ask_remove(d),
            "l" => d.pane = Pane::Logs,
            "i" => d.pane = Pane::Details,
            "o" => open_port(d, tx),
            "/" => {
                d.pane = Pane::Logs;
                d.searching = true;
            }
            _ => return false,
        },
        _ => return false,
    }
    true
}

fn ask_remove(d: &mut Docker) {
    d.confirm = d.current().map(|c| Confirm::Remove {
        id: c.id.clone(),
        name: c.name.clone(),
    });
}

fn sample_container(
    id: &str,
    name: &str,
    image: &str,
    status: Status,
    ports: &str,
    project: Option<&str>,
) -> Container {
    Container {
        id: format!("{id}{}", "0".repeat(64 - id.len())),
        name: project.map_or(name.to_string(), |p| format!("{p}-{name}-1")),
        image: image.into(),
        status,
        line: String::new(),
        ports: self::ports(ports),
        project: project.map(Into::into),
        service: project.map(|_| name.to_string()),
        config: project.map(|p| format!("/Users/me/Codes/{p}/compose.yaml")),
        dir: project.map(|p| format!("/Users/me/Codes/{p}")),
    }
}

/// A panel with nothing but `engine`, for the empty states' scenes.
pub fn state(engine: Engine) -> Docker {
    Docker {
        engine: Some(engine),
        ..Docker::default()
    }
}

/// Fixed containers, stats and logs for the snapshot scene and tests.
pub fn sample() -> Docker {
    let fm = Some("frogo-master");
    let cs = vec![
        sample_container(
            "3f9c2e1a7b04",
            "api",
            "frogo-api:dev",
            Status::Healthy,
            "0.0.0.0:8080->8080/tcp, :::8080->8080/tcp, 0.0.0.0:9229->9229/tcp",
            fm,
        ),
        sample_container(
            "8a1d0c33e9f2",
            "db",
            "postgres:16",
            Status::Running,
            "0.0.0.0:5432->5432/tcp",
            fm,
        ),
        sample_container(
            "51b7e4d2a0c8",
            "redis",
            "redis:7-alpine",
            Status::Running,
            "0.0.0.0:6379->6379/tcp",
            fm,
        ),
        sample_container("c04e9a7f1b36", "worker", "frogo-worker:dev", Status::Exited(1), "", fm),
        sample_container(
            "7d2f8b6c4e10",
            "web",
            "sephiro-web:latest",
            Status::Restarting,
            "",
            Some("sephiro"),
        ),
        sample_container(
            "e6a3c9d1f582",
            "minio",
            "minio/minio",
            Status::Running,
            "0.0.0.0:9000-9001->9000-9001/tcp",
            Some("sephiro"),
        ),
        sample_container("2b8e5f0a9d47", "pg-scratch", "postgres:15", Status::Exited(0), "", None),
    ];
    let mut d = Docker {
        engine: Some(Engine::Ready {
            context: "desktop-linux".into(),
        }),
        here: Some(PathBuf::from("/Users/me/Codes/frogo-master")),
        ..Docker::default()
    };
    let st = |cpu: f32, mib: u64| Stats {
        cpu,
        mem: mib << 20,
        limit: 768 << 20,
    };
    d.stats = HashMap::from([
        ("frogo-master-api-1".to_string(), st(2.1, 184)),
        ("frogo-master-db-1".to_string(), st(0.4, 96)),
        ("frogo-master-redis-1".to_string(), st(0.1, 12)),
        ("sephiro-web-1".to_string(), st(38.2, 140)),
        ("sephiro-minio-1".to_string(), st(0.3, 88)),
    ]);
    d.set_containers(cs);
    d.detail = Some(Detail {
        id: d.selected.clone().unwrap_or_default(),
        env: 14,
        mounts: vec![
            "~/Codes/frogo-master/src → /app/src".into(),
            "frogo-master_node_modules → /app/node_modules (volume)".into(),
        ],
        started: Some("2026-12-17 18:52:40".into()),
    });
    d.push_logs(
        [
            "21:04:11 info  listening on :8080",
            "21:04:11 info  db connected pool=10 host=db:5432",
            "21:04:12 info  GET  /health 200 2ms",
            "21:05:40 info  POST /api/invoices/8841/finalize 200 64ms",
            "21:06:03 info  GET  /api/session 304 4ms",
            "21:06:48 warn  POST /api/invoices 422 12ms",
            "21:06:48 error ZodError: lines[0].quantity must be positive",
            "21:06:48 error     at parseInvoice (src/billing/invoice.ts:21:9)",
            "21:07:02 info  GET  /api/invoices 200 18ms",
            "21:07:02 info  GET  /api/invoices/8841 200 9ms",
            "21:07:10 info  queue: 2 jobs waiting, worker offline since=21:04:02",
            "21:07:31 info  GET  /health 200 1ms",
        ]
        .map(String::from),
    );
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    const PS: &str = r#"{"Command":"\"docker-entrypoint.s…\"","CreatedAt":"2026-12-17 18:52:40 +0000 UTC","ID":"3f9c2e1a7b04aa","Image":"frogo-api:dev","Labels":"com.docker.compose.project=frogo,com.docker.compose.service=api,com.docker.compose.project.config_files=/w/frogo/compose.yaml,/w/frogo/compose.dev.yaml,com.docker.compose.project.working_dir=/w/frogo","Names":"frogo-api-1","Ports":"0.0.0.0:8080->8080/tcp, :::8080->8080/tcp, 9229/tcp","State":"running","Status":"Up 2 hours (healthy)"}
{"ID":"c04e9a7f1b36","Image":"frogo-worker:dev","Labels":"com.docker.compose.project=frogo,com.docker.compose.service=worker","Names":"frogo-worker-1","Ports":"","State":"exited","Status":"Exited (137) 5 minutes ago"}
not json
{"ID":"2b8e5f0a9d47","Image":"postgres:15","Labels":"","Names":"pg-scratch","Ports":"","State":"exited","Status":"Exited (0) 2 days ago"}
{"ID":"7d2f","Image":"x","Labels":"","Names":"web","Ports":"0.0.0.0:9000-9001->9000-9001/tcp","State":"restarting","Status":"Restarting (1) 3 seconds ago"}"#;

    #[test]
    fn ps_lines_parse_into_containers() {
        let cs = parse_ps(PS);
        assert_eq!(cs.len(), 4, "the line that is not JSON is skipped");
        let api = &cs[0];
        assert_eq!(
            (api.name.as_str(), api.label(), api.status),
            ("frogo-api-1", "api", Status::Healthy)
        );
        assert_eq!(api.project.as_deref(), Some("frogo"));
        assert_eq!(
            api.config.as_deref(),
            Some("/w/frogo/compose.yaml,/w/frogo/compose.dev.yaml")
        );
        assert_eq!(api.dir.as_deref(), Some("/w/frogo"));
        assert_eq!(api.short_id(), "3f9c2e1a7b04");
        assert_eq!(
            api.ports,
            [
                Port {
                    host: Some("8080".into()),
                    open: Some(8080),
                    target: "8080/tcp".into()
                },
                Port {
                    host: None,
                    open: None,
                    target: "9229/tcp".into()
                },
            ]
        );
        assert_eq!(cs[1].status, Status::Exited(137));
        assert_eq!(cs[1].status.word(), "exited 137");
        assert_eq!(cs[2].status.word(), "stopped");
        assert!(cs[2].project.is_none() && !cs[2].status.up());
        assert_eq!(cs[3].status, Status::Restarting);
        assert_eq!(cs[3].ports[0].open, Some(9000));
        assert_eq!(cs[3].ports[0].host.as_deref(), Some("9000-9001"));
    }

    #[test]
    fn stats_parse_percent_and_sizes() {
        let out = r#"{"BlockIO":"0B / 0B","CPUPerc":"2.10%","Container":"3f9c","ID":"3f9c","MemPerc":"23.9%","MemUsage":"184MiB / 768MiB","Name":"frogo-api-1","NetIO":"1kB / 0B","PIDs":"11"}
{"CPUPerc":"0.00%","MemUsage":"1.5GiB / 7.6GiB","Name":"db"}"#;
        let st = parse_stats(out);
        assert_eq!(st["frogo-api-1"].cpu, 2.1);
        assert_eq!(st["frogo-api-1"].mem, 184 << 20);
        assert_eq!(st["frogo-api-1"].limit, 768 << 20);
        assert_eq!(st["db"].mem, (1.5 * 1024.0 * 1024.0 * 1024.0) as u64);
        assert_eq!(bytes("512kB"), Some(512_000));
        assert_eq!(bytes("0B"), Some(0));
        assert_eq!(bytes("lots"), None);
    }

    #[test]
    fn inspect_counts_the_environment_and_names_the_mounts() {
        let out = r#"[{"Id":"abc","State":{"StartedAt":"2026-12-17T18:52:40.123Z"},"Config":{"Env":["A=1","B=2","PATH=/bin"]},
            "Mounts":[{"Type":"bind","Source":"/Users/me/w/src","Destination":"/app/src"},
                      {"Type":"volume","Name":"data","Source":"/var/lib/docker/volumes/data/_data","Destination":"/data"}]}]"#;
        let d = parse_inspect(out, Some(Path::new("/Users/me"))).unwrap();
        assert_eq!(d.env, 3);
        assert_eq!(d.mounts, ["~/w/src → /app/src", "data → /data (volume)"]);
        assert_eq!(d.started.as_deref(), Some("2026-12-17 18:52:40"));
        assert!(parse_inspect("[]", None).is_none());
    }

    #[test]
    fn groups_put_this_folders_project_first_and_no_project_last() {
        let cs = sample().containers;
        let gs = groups(&cs, Some(Path::new("/Users/me/Codes/frogo-master/app")));
        let names: Vec<_> = gs.iter().map(|g| g.project.as_deref()).collect();
        assert_eq!(names, [Some("frogo-master"), Some("sephiro"), None]);
        assert!(gs[0].here && !gs[1].here && !gs[2].here);
        let labels: Vec<_> = gs[0].items.iter().map(|&i| cs[i].label()).collect();
        assert_eq!(labels, ["api", "db", "redis", "worker"]);
        let gs = groups(&cs, Some(Path::new("/tmp")));
        assert_eq!(
            gs.iter().map(|g| g.project.as_deref()).collect::<Vec<_>>(),
            [Some("frogo-master"), Some("sephiro"), None]
        );
        assert!(gs.iter().all(|g| !g.here));
    }

    #[test]
    fn the_engine_is_missing_stopped_or_ready() {
        assert_eq!(engine(&Probe::default()), Engine::Missing);
        let stopped = |context: &str, host: &str, installed: Vec<Runtime>| {
            engine(&Probe {
                cli: true,
                context: context.into(),
                host: host.into(),
                server: false,
                installed,
            })
        };
        let runtime_of = |e: Engine| match e {
            Engine::Stopped { runtime, .. } => runtime,
            e => panic!("{e:?}"),
        };
        assert_eq!(
            runtime_of(stopped(
                "orbstack",
                "unix:///Users/me/.orbstack/run/docker.sock",
                vec![]
            )),
            Some(Runtime::OrbStack)
        );
        assert_eq!(runtime_of(stopped("kiri", "", vec![])), Some(Runtime::Kiri));
        assert_eq!(
            runtime_of(stopped("default", "unix:///Users/me/.kiri/run/docker.sock", vec![])),
            Some(Runtime::Kiri)
        );
        assert_eq!(
            runtime_of(stopped("desktop-linux", "", vec![])),
            Some(Runtime::DockerDesktop)
        );
        assert_eq!(
            runtime_of(stopped("rancher-desktop", "", vec![])),
            Some(Runtime::Rancher)
        );
        assert_eq!(runtime_of(stopped("colima", "", vec![])), Some(Runtime::Colima));
        assert_eq!(
            runtime_of(stopped(
                "default",
                "unix:///var/run/docker.sock",
                vec![Runtime::OrbStack]
            )),
            Some(Runtime::OrbStack)
        );
        assert_eq!(
            runtime_of(stopped("default", "unix:///var/run/docker.sock", vec![])),
            None
        );
        let ready = engine(&Probe {
            cli: true,
            context: "orbstack".into(),
            server: true,
            ..Probe::default()
        });
        assert_eq!(
            ready,
            Engine::Ready {
                context: "orbstack".into()
            }
        );
        assert_eq!(Runtime::Kiri.start(), "open -a 'Kiri'");
        assert_eq!(Runtime::Colima.start(), "colima start");
    }

    #[test]
    fn the_selection_survives_a_refresh_and_moves_on_when_its_container_goes() {
        let mut d = sample();
        assert_eq!(
            d.current().map(Container::label),
            Some("api"),
            "the first in this folder"
        );
        d.step(1);
        assert_eq!(d.current().map(Container::label), Some("db"));
        d.push_logs(["a".to_string()]);
        let cs = d.containers.clone();
        d.set_containers(cs.clone());
        assert_eq!(d.current().map(Container::label), Some("db"));
        assert_eq!(d.logs, ["a"], "the same container keeps its logs");
        d.set_containers(cs.into_iter().filter(|c| c.label() != "db").collect());
        assert_eq!(d.current().map(Container::label), Some("api"));
        assert!(d.logs.is_empty() && d.following);
        d.step(-5);
        assert_eq!(d.current().map(Container::label), Some("api"));
        d.step(100);
        assert_eq!(d.current().map(Container::label), Some("pg-scratch"));
    }

    #[test]
    fn logs_keep_the_latest_lines_and_filter_by_search() {
        let mut d = Docker::default();
        d.push_logs((0..LOG_LINES + 10).map(|i| format!("line {i}")));
        assert_eq!(d.logs.len(), LOG_LINES);
        assert_eq!(d.logs[0], "line 10");
        d.search = "LINE 500".into();
        d.refilter();
        assert_eq!(
            d.shown.iter().map(|&i| d.logs[i].as_str()).collect::<Vec<_>>(),
            [
                "line 500",
                "line 5000",
                "line 5001",
                "line 5002",
                "line 5003",
                "line 5004",
                "line 5005",
                "line 5006",
                "line 5007",
                "line 5008",
                "line 5009"
            ]
        );
    }

    #[test]
    fn only_removing_and_compose_down_ask_first() {
        let mut d = sample();
        assert_eq!(d.toggle_op(), Some(Op::Stop(d.selected.clone().unwrap())));
        d.step(3);
        assert_eq!(d.current().map(Container::label), Some("worker"));
        assert!(matches!(d.toggle_op(), Some(Op::Start(_))));
        ask_remove(&mut d);
        assert!(matches!(&d.confirm, Some(Confirm::Remove { name, .. }) if name == "frogo-master-worker-1"));
        assert!(matches!(d.confirmed(), Some(Op::Remove(_))));
        assert!(d.confirm.is_none() && d.confirmed().is_none());
        d.confirm = Some(Confirm::Down {
            project: "frogo-master".into(),
        });
        assert_eq!(d.confirmed().unwrap().args(), ["compose", "-p", "frogo-master", "down"]);
        let up = d.up_op().unwrap().args();
        assert_eq!(
            up,
            [
                "compose",
                "-p",
                "frogo-master",
                "-f",
                "/Users/me/Codes/frogo-master/compose.yaml",
                "--project-directory",
                "/Users/me/Codes/frogo-master",
                "up",
                "-d"
            ]
        );
    }
}
