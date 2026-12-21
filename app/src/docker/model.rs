//! What the panel knows about containers and engines, parsed from the `docker` program's output.

use super::*;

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
            Status::Running => crate::t!("docker.status.running").into(),
            Status::Healthy => crate::t!("docker.status.healthy").into(),
            Status::Unhealthy => crate::t!("docker.status.unhealthy").into(),
            Status::Starting => crate::t!("docker.status.starting").into(),
            Status::Restarting => crate::t!("docker.status.restarting").into(),
            Status::Paused => crate::t!("docker.status.paused").into(),
            Status::Exited(0) => crate::t!("docker.status.stopped").into(),
            Status::Exited(code) => crate::t!("docker.status.exited", code = code),
            Status::Created => crate::t!("docker.status.created").into(),
            Status::Dead => crate::t!("docker.status.dead").into(),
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

pub(super) fn status(state: &str, line: &str, health: &str) -> Status {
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
                        "volume" => crate::t!("docker.mount.volume", name = s("Name"), to = s("Destination")),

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

    /// The Homebrew command that installs it.
    pub fn install(self) -> &'static str {
        match self {
            Runtime::DockerDesktop => "brew install --cask docker",
            Runtime::Kiri => "brew install --cask libracoder/kiri/kiri",
            Runtime::OrbStack => "brew install --cask orbstack",
            Runtime::Rancher => "brew install --cask rancher",
            Runtime::Colima => "brew install colima docker",
        }
    }

    /// Its website, without the scheme, where it can be downloaded.
    pub fn site(self) -> &'static str {
        match self {
            Runtime::DockerDesktop => "docker.com/products/docker-desktop",
            Runtime::Kiri => "runkiri.com",
            Runtime::OrbStack => "orbstack.dev",
            Runtime::Rancher => "rancherdesktop.io",
            Runtime::Colima => "colima.run",
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            Runtime::DockerDesktop => crate::t!("docker.runtime.docker-desktop"),
            Runtime::Kiri => crate::t!("docker.runtime.kiri"),
            Runtime::OrbStack => crate::t!("docker.runtime.orbstack"),
            Runtime::Rancher => crate::t!("docker.runtime.rancher"),
            Runtime::Colima => crate::t!("docker.runtime.colima"),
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
