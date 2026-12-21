//! The panel's threads. One asks `docker` for the engine, the containers and their stats every
//! two seconds while the pane shows (every five while there is no engine), inspects the selected
//! container and runs the actions; another follows the selected container's logs. Each stops
//! when the panel drops its handle.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use rune::Waker;

use super::{Container, Detail, Engine, Op, Probe, Runtime, Stats, engine, parse_inspect, parse_ps, parse_stats};

/// What the thread found.
pub enum News {
    /// Where `brew` is, asked while there is no engine.
    Brew(Option<PathBuf>),
    Engine(Engine),
    Containers(Vec<Container>),
    Stats(HashMap<String, Stats>),
    Detail(Detail),
    /// An action ended: nothing to say, or what went wrong.
    Done(Result<(), String>),
}

enum Ask {
    Refresh,
    Inspect(String),
    Run(Op),
}

/// The UI side of the thread; dropping it stops the thread.
pub struct Worker {
    news: Receiver<News>,
    ask: Sender<Ask>,
}

impl Worker {
    pub fn start(wake: Waker) -> std::io::Result<Self> {
        let (ask, asks) = channel();
        let (tx, news) = channel();
        std::thread::Builder::new()
            .name("docker".into())
            .spawn(move || run(asks, tx, wake))?;
        Ok(Worker { news, ask })
    }

    pub fn news(&self) -> Vec<News> {
        self.news.try_iter().collect()
    }

    pub fn refresh(&self) {
        let _ = self.ask.send(Ask::Refresh);
    }

    pub fn inspect(&self, id: String) {
        let _ = self.ask.send(Ask::Inspect(id));
    }

    pub fn run(&self, op: Op) {
        let _ = self.ask.send(Ask::Run(op));
    }
}

/// The `docker` program: on `PATH`, else where the engines put theirs.
pub fn docker() -> Option<&'static Path> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
            let path = std::env::var_os("PATH").unwrap_or_default();
            std::env::split_paths(&path)
                .chain([
                    PathBuf::from("/usr/local/bin"),
                    PathBuf::from("/opt/homebrew/bin"),
                    home.join(".orbstack/bin"),
                    home.join(".rd/bin"),
                    home.join(".kiri/bin"),
                    PathBuf::from("/Applications/Docker.app/Contents/Resources/bin"),
                ])
                .map(|d| d.join("docker"))
                .find(|p| p.is_file())
        })
        .as_deref()
}

/// The `brew` program: on `PATH`, else where Homebrew installs it. An app opened from the Dock has
/// neither folder in its `PATH`.
fn brew() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from))
        .map(|d| d.join("brew"))
        .find(|p| p.is_file())
}

/// Runs `docker args`, giving up after `limit`: its output, or what it said went wrong.
fn docker_out(args: &[&str], limit: Duration) -> Result<String, String> {
    let program = docker().ok_or_else(|| crate::t!("docker.error.missing").to_string())?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut out = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(o) = &mut out {
            let _ = o.read_to_string(&mut s);
        }
        s
    });
    let end = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(crate::t!("docker.error.timeout").into());
            }
        }
    };
    let stdout = reader.join().unwrap_or_default();
    if status.success() {
        Ok(stdout)
    } else {
        let mut err = String::new();
        if let Some(e) = &mut child.stderr {
            let _ = e.read_to_string(&mut err);
        }
        Err(err
            .lines()
            .next()
            .unwrap_or(crate::t!("docker.error.failed"))
            .trim()
            .to_string())
    }
}

fn probe() -> Probe {
    let installed = [
        Runtime::DockerDesktop,
        Runtime::Kiri,
        Runtime::OrbStack,
        Runtime::Rancher,
    ]
    .into_iter()
    .filter(|r| {
        r.app()
            .is_some_and(|a| Path::new(&format!("/Applications/{a}.app")).exists())
    })
    .collect();
    if docker().is_none() {
        return Probe {
            installed,
            ..Probe::default()
        };
    }
    let short = Duration::from_secs(5);
    let context = docker_out(&["context", "show"], short)
        .unwrap_or_default()
        .trim()
        .to_string();
    let host = std::env::var("DOCKER_HOST")
        .ok()
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| {
            docker_out(&["context", "inspect", "--format", "{{.Endpoints.docker.Host}}"], short)
                .unwrap_or_default()
                .trim()
                .to_string()
        });
    let server = docker_out(&["version", "--format", "{{.Server.Version}}"], short).is_ok_and(|v| !v.trim().is_empty());
    Probe {
        cli: true,
        context,
        host,
        server,
        installed,
    }
}

fn run(asks: Receiver<Ask>, tx: Sender<News>, wake: Waker) {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let send = |n: News| {
        let ok = tx.send(n).is_ok();
        wake();
        ok
    };
    let mut inspect: Option<String> = None;
    loop {
        let e = engine(&probe());
        let ready = matches!(e, Engine::Ready { .. });
        if !ready && tx.send(News::Brew(brew())).is_err() {
            return;
        }
        if !send(News::Engine(e)) {
            return;
        }
        if ready {
            if let Ok(out) = docker_out(&["ps", "-a", "--no-trunc", "--format", "json"], Duration::from_secs(10)) {
                send(News::Containers(parse_ps(&out)));
            }
            if let Some(id) = &inspect
                && let Ok(out) = docker_out(&["inspect", id], Duration::from_secs(5))
                && let Some(d) = parse_inspect(&out, home.as_deref())
            {
                send(News::Detail(d));
            }
            if let Ok(out) = docker_out(&["stats", "--no-stream", "--format", "json"], Duration::from_secs(10)) {
                send(News::Stats(parse_stats(&out)));
            }
        }
        let wait = if ready {
            Duration::from_secs(2)
        } else {
            Duration::from_secs(5)
        };
        let until = Instant::now() + wait;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match asks.recv_timeout(left) {
                Ok(Ask::Refresh) => break,
                Ok(Ask::Inspect(id)) => {
                    if let Ok(out) = docker_out(&["inspect", &id], Duration::from_secs(5))
                        && let Some(d) = parse_inspect(&out, home.as_deref())
                    {
                        send(News::Detail(d));
                    }
                    inspect = Some(id);
                }
                Ok(Ask::Run(op)) => {
                    let tx = tx.clone();
                    let wake = wake.clone();
                    std::thread::spawn(move || {
                        let args = op.args();
                        let args: Vec<&str> = args.iter().map(String::as_str).collect();
                        let done = docker_out(&args, Duration::from_secs(120)).map(|_| ());
                        let _ = tx.send(News::Done(done));
                        wake();
                    });
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

/// `docker logs -f` on one container; dropping it ends the process.
pub struct Tail {
    pub id: String,
    child: Child,
    lines: Receiver<String>,
}

impl Tail {
    pub fn start(id: String, wake: Waker) -> std::io::Result<Self> {
        let program = docker().ok_or_else(|| std::io::Error::other("no docker"))?;
        let mut child = Command::new(program)
            .args(["logs", "-f", "--tail", "500", &id])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let (tx, lines) = channel();
        let pipes: [Box<dyn Read + Send>; 2] = [
            Box::new(child.stdout.take().ok_or_else(|| std::io::Error::other("no stdout"))?),
            Box::new(child.stderr.take().ok_or_else(|| std::io::Error::other("no stderr"))?),
        ];
        for pipe in pipes {
            let (tx, wake) = (tx.clone(), wake.clone());
            std::thread::Builder::new().name("docker logs".into()).spawn(move || {
                for line in BufReader::new(pipe).lines() {
                    let Ok(line) = line else { return };
                    if tx.send(line.replace('\t', "    ")).is_err() {
                        return;
                    }
                    wake();
                }
            })?;
        }
        Ok(Tail { id, child, lines })
    }

    pub fn lines(&self) -> Vec<String> {
        self.lines.try_iter().collect()
    }
}

impl Drop for Tail {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
