//! The hosts to connect to: the ones saved in Lena's settings (`~/.config/lena/hosts`,
//! in `ssh_config` format, the only file this writes), the concrete hosts of `~/.ssh/config`
//! (read, never written), the Tailscale peers, and the hosts recently reached over `ssh` in this
//! terminal (`~/.config/lena/recent-hosts`). A name listed by more than one source shows
//! once, from the first of them in that order.
//!
//! Only hosts that answer SSH can be connected to: a Tailscale peer must be online and either
//! run Tailscale SSH or answer on port 22 (asked once, off the UI thread, each time the hosts
//! page or picker opens), and a `~/.ssh/config` host that only serves Git (GitHub and the like)
//! is never offered.

pub mod config;
pub mod tailscale;

use std::collections::HashMap;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use config::Entry;
use rune::{TextEdit, Waker};
use tailscale::{Tailnet, Watcher};

/// How many recent hosts are kept.
const RECENT: usize = 12;
/// How long a peer may take to answer on port 22.
const PROBE_TIMEOUT: Duration = Duration::from_millis(300);
/// Hosts that serve Git over SSH but give no shell.
const GIT_HOSTS: &[&str] = &[
    "github.com",
    "gitlab.com",
    "bitbucket.org",
    "ssh.dev.azure.com",
    "codeberg.org",
];

/// Whether a host can be reached over SSH.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// It answers SSH, or (for hosts the user named) is assumed to.
    Ssh,
    /// A Tailscale peer whose port 22 is still being asked.
    Checking,
    /// A Tailscale peer that is online without SSH.
    NoSsh,
    /// A Tailscale peer that is offline.
    Offline,
    /// A Git service: `ssh` reaches it, but there is no shell.
    GitOnly,
}

impl Reach {
    /// What a row says instead of offering Connect; `None` when it can be connected to.
    pub fn label(self) -> Option<&'static str> {
        match self {
            Reach::Ssh => None,
            Reach::Checking => Some(crate::t!("hosts.reach.checking")),
            Reach::NoSsh => Some(crate::t!("hosts.reach.no-ssh")),
            Reach::Offline => Some(crate::t!("hosts.reach.offline")),
            Reach::GitOnly => Some(crate::t!("hosts.reach.git-only")),
        }
    }
}

/// Whether a host only serves Git: a known Git service, or an entry whose user is `git`.
pub fn git_only(name: &str, hostname: Option<&str>, user: Option<&str>) -> bool {
    let known = |h: &str| GIT_HOSTS.iter().any(|g| h.eq_ignore_ascii_case(g));
    known(name) || hostname.is_some_and(known) || user == Some("git")
}

/// Where a host comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Saved,
    Config,
    Tailscale,
    Recent,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Saved => crate::t!("hosts.kind.saved"),
            Kind::Config => crate::t!("hosts.kind.config"),
            Kind::Tailscale => crate::t!("hosts.kind.tailscale"),
            Kind::Recent => crate::t!("hosts.kind.recent"),
        }
    }
}

/// A host to connect to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub name: String,
    pub hostname: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub kind: Kind,
    /// Whether a Tailscale peer is online; `None` for other hosts.
    pub online: Option<bool>,
    pub reach: Reach,
}

impl Host {
    /// Whether it can be connected to.
    pub fn connectable(&self) -> bool {
        self.reach == Reach::Ssh
    }

    /// The command that connects to it. Hosts from `~/.ssh/config` and recent ones go by name,
    /// so `ssh` applies the config; saved hosts spell out what they set.
    pub fn argv(&self) -> Vec<String> {
        let mut argv = vec!["ssh".to_string()];
        match self.kind {
            Kind::Config | Kind::Recent => argv.push(self.name.clone()),
            Kind::Tailscale => argv.push(self.hostname.clone().unwrap_or_else(|| self.name.clone())),
            Kind::Saved => {
                if let Some(port) = self.port {
                    argv.extend(["-p".to_string(), port.to_string()]);
                }
                let host = self.hostname.clone().unwrap_or_else(|| self.name.clone());
                argv.push(match &self.user {
                    Some(user) => format!("{user}@{host}"),
                    None => host,
                });
            }
        }
        argv
    }

    /// Where it connects, as `user@host:port`, or what it is when that says nothing more.
    pub fn detail(&self) -> String {
        let host = self.hostname.as_deref().unwrap_or(&self.name);
        let mut out = match &self.user {
            Some(user) => format!("{user}@{host}"),
            None => host.to_string(),
        };
        if let Some(port) = self.port.filter(|p| *p != 22) {
            out.push_str(&format!(":{port}"));
        }
        if out == self.name {
            self.kind.label().to_string()
        } else {
            out
        }
    }
}

/// The settings form that adds or edits a saved host.
#[derive(Default)]
pub struct Draft {
    /// The saved host being edited, by name; `None` while adding one.
    pub editing: Option<String>,
    pub name: TextEdit,
    pub hostname: TextEdit,
    pub user: TextEdit,
    pub port: TextEdit,
    /// Why the last save was refused.
    pub error: Option<String>,
}

impl Draft {
    /// The form filled in with `e`, to edit it.
    pub fn of(e: &Entry) -> Self {
        Draft {
            editing: Some(e.alias.clone()),
            name: TextEdit::new(e.alias.clone()),
            hostname: TextEdit::new(e.hostname.clone().unwrap_or_default()),
            user: TextEdit::new(e.user.clone().unwrap_or_default()),
            port: TextEdit::new(e.port.map(|p| p.to_string()).unwrap_or_default()),
            error: None,
        }
    }

    /// The entry the form describes, or why it cannot be saved.
    pub fn entry(&self) -> Result<Entry, String> {
        let word = |e: &TextEdit| Some(e.text.trim().to_string()).filter(|s| !s.is_empty());
        let name = word(&self.name).ok_or(crate::t!("hosts.error.no-name"))?;
        if name.contains(char::is_whitespace) || name.contains(['*', '?', '!', '"']) {
            return Err(crate::t!("hosts.error.bad-name").into());
        }
        let port = match word(&self.port) {
            Some(p) => Some(
                p.parse::<u16>()
                    .ok()
                    .filter(|p| *p > 0)
                    .ok_or(crate::t!("hosts.error.port"))?,
            ),
            None => None,
        };
        let hostname = word(&self.hostname);
        let user = word(&self.user);
        if [&hostname, &user]
            .into_iter()
            .flatten()
            .any(|v| v.contains(char::is_whitespace))
        {
            return Err(crate::t!("hosts.error.spaces").into());
        }
        Ok(Entry {
            alias: name,
            hostname,
            user,
            port,
        })
    }
}

/// Every host source, and the settings form.
#[derive(Default)]
pub struct Hosts {
    pub saved: Vec<Entry>,
    pub config: Vec<Entry>,
    /// Hosts reached over `ssh` in this terminal, most recent first.
    pub recent: Vec<String>,
    pub tailnet: Option<Tailnet>,
    /// Why there is no tailnet, once Tailscale has been looked for.
    pub absence: Option<tailscale::Absence>,
    pub draft: Draft,
    /// Whether port 22 answered on each Tailscale peer asked, by peer name.
    pub ports: HashMap<String, bool>,
    /// Whether the hosts page lists hosts and devices that cannot be connected to.
    pub show_all: bool,
    /// Whether the hosts page or picker is open, so a newly seen peer is asked at once.
    pub showing: bool,
    /// The answers of the port 22 check under way.
    probe: Option<Receiver<(String, bool)>>,
    wake: Option<Waker>,
    /// Where the saved and recent hosts live; `None` in scenes and tests, which write nothing.
    dir: Option<PathBuf>,
    watcher: Option<Watcher>,
}

impl Hosts {
    /// Reads every source and starts asking Tailscale in the background.
    pub fn load(wake: Waker) -> Self {
        let home = crate::tab::home().unwrap_or_else(|| PathBuf::from("/"));
        let dir = crate::settings::path().and_then(|p| p.parent().map(Path::to_path_buf));
        let read = |name: &str| dir.as_ref().and_then(|d| std::fs::read_to_string(d.join(name)).ok());
        Hosts {
            saved: read("hosts").map(|t| config::parse(&t)).unwrap_or_default(),
            config: config::load(&home.join(".ssh/config"), &home),
            recent: read("recent-hosts").map(|t| recent(&t)).unwrap_or_default(),
            tailnet: None,
            draft: Draft::default(),
            dir,
            watcher: Watcher::start(wake.clone()),
            wake: Some(wake),
            ..Hosts::default()
        }
    }

    /// Takes Tailscale's latest answer and the port checks' answers; true when either changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some(rx) = &self.probe {
            for (name, open) in rx.try_iter() {
                changed |= self.ports.insert(name, open) != Some(open);
            }
            if let Err(std::sync::mpsc::TryRecvError::Disconnected) = rx.try_recv() {
                self.probe = None;
            }
        }
        if let Some(lookup) = self.watcher.as_ref().and_then(Watcher::latest) {
            (self.tailnet, self.absence) = match lookup {
                Ok(t) => (Some(t), None),
                Err(why) => (None, Some(why)),
            };
            if self.showing {
                self.check(false);
            }
            changed = true;
        }
        changed
    }

    /// Stops asking Tailscale while the window is off screen, and asks again when it shows.
    pub fn pause(&self, paused: bool) {
        if let Some(watcher) = &self.watcher {
            watcher.pause(paused);
        }
    }

    /// Notes whether the hosts page or picker is showing; opening it asks every online peer
    /// without Tailscale SSH whether port 22 answers.
    pub fn show(&mut self, showing: bool) {
        if showing && !self.showing {
            self.check(true);
        }
        self.showing = showing;
    }

    /// Asks the online peers without Tailscale SSH (all of them, or only those not asked yet)
    /// whether port 22 answers, each on its own short-lived thread. Does nothing without a waker
    /// (scenes and tests) or while a check is under way.
    fn check(&mut self, all: bool) {
        let Some(wake) = self.wake.clone() else { return };
        if self.probe.is_some() {
            return;
        }
        let peers: Vec<(String, String)> = self
            .tailnet
            .iter()
            .filter(|t| t.connected())
            .flat_map(|t| &t.peers)
            .filter(|p| p.online && !p.ssh && (all || !self.ports.contains_key(&p.name)))
            .filter_map(|p| Some((p.name.clone(), p.ip.clone()?)))
            .collect();
        if peers.is_empty() {
            return;
        }
        let (tx, rx) = channel();
        for (name, ip) in peers {
            let (tx, wake) = (tx.clone(), wake.clone());
            let spawned = std::thread::Builder::new().name("ssh-probe".into()).spawn(move || {
                let open = ip
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| TcpStream::connect_timeout(&SocketAddr::new(ip, 22), PROBE_TIMEOUT).is_ok());
                let _ = tx.send((name, open));
                wake();
            });
            if spawned.is_err() {
                return;
            }
        }
        self.probe = Some(rx);
    }

    /// How a Tailscale peer can be reached.
    fn peer_reach(&self, p: &tailscale::Peer) -> Reach {
        match (p.online, p.ssh, self.ports.get(&p.name)) {
            (false, _, _) => Reach::Offline,
            (true, true, _) | (true, false, Some(true)) => Reach::Ssh,
            (true, false, Some(false)) => Reach::NoSsh,
            (true, false, None) => Reach::Checking,
        }
    }

    /// The hosts that can be connected to, for the picker.
    pub fn connectable(&self) -> Vec<Host> {
        self.all().into_iter().filter(Host::connectable).collect()
    }

    /// The hosts page's two lists: the SSH hosts (saved, `~/.ssh/config`, recent) and the
    /// Tailscale devices, each without what cannot be connected to unless [`Hosts::show_all`];
    /// a device still being checked always shows.
    pub fn sections(&self) -> (Vec<Host>, Vec<Host>) {
        let keep = |h: &Host| self.show_all || h.connectable() || h.reach == Reach::Checking;
        self.all()
            .into_iter()
            .filter(keep)
            .partition(|h| h.kind != Kind::Tailscale)
    }

    /// Every host, each name once: saved, then `~/.ssh/config`, Tailscale peers and recent ones.
    pub fn all(&self) -> Vec<Host> {
        let mut out: Vec<Host> = Vec::new();
        let mut push = |h: Host| {
            if !out.iter().any(|o| o.name.eq_ignore_ascii_case(&h.name)) {
                out.push(h);
            }
        };
        let of = |e: &Entry, kind| Host {
            name: e.alias.clone(),
            hostname: e.hostname.clone(),
            user: e.user.clone(),
            port: e.port,
            kind,
            online: None,
            reach: if kind == Kind::Config && git_only(&e.alias, e.hostname.as_deref(), e.user.as_deref()) {
                Reach::GitOnly
            } else {
                Reach::Ssh
            },
        };
        self.saved.iter().for_each(|e| push(of(e, Kind::Saved)));
        self.config.iter().for_each(|e| push(of(e, Kind::Config)));
        for p in self.tailnet.iter().filter(|t| t.connected()).flat_map(|t| &t.peers) {
            push(Host {
                name: p.name.clone(),
                hostname: Some(p.target()),
                user: None,
                port: None,
                kind: Kind::Tailscale,
                online: Some(p.online),
                reach: self.peer_reach(p),
            });
        }
        for name in &self.recent {
            push(Host {
                name: name.clone(),
                hostname: None,
                user: None,
                port: None,
                kind: Kind::Recent,
                online: None,
                reach: if git_only(name, None, None) {
                    Reach::GitOnly
                } else {
                    Reach::Ssh
                },
            });
        }
        out
    }

    /// Notes that a pane just connected to `host`; true when the list changed.
    pub fn remember(&mut self, host: &str) -> bool {
        if host.is_empty() || self.recent.first().is_some_and(|h| h == host) {
            return false;
        }
        self.recent.retain(|h| h != host);
        self.recent.insert(0, host.to_string());
        self.recent.truncate(RECENT);
        self.write("recent-hosts", self.recent.join("\n") + "\n");
        true
    }

    /// Saves the form's host, replacing the one it edits; false (with the reason in the form)
    /// when it is not valid or its name is taken.
    pub fn save_draft(&mut self) -> bool {
        let entry = match self.draft.entry() {
            Ok(e) => e,
            Err(why) => {
                self.draft.error = Some(why);
                return false;
            }
        };
        let editing = self.draft.editing.clone();
        if editing.as_deref() != Some(entry.alias.as_str()) && self.saved.iter().any(|e| e.alias == entry.alias) {
            self.draft.error = Some(crate::t!("hosts.error.taken", name = entry.alias));
            return false;
        }
        match editing.and_then(|name| self.saved.iter().position(|e| e.alias == name)) {
            Some(i) => self.saved[i] = entry,
            None => self.saved.push(entry),
        }
        self.draft = Draft::default();
        self.write_saved();
        true
    }

    /// Removes the saved host called `name`.
    pub fn remove(&mut self, name: &str) {
        self.saved.retain(|e| e.alias != name);
        if self.draft.editing.as_deref() == Some(name) {
            self.draft = Draft::default();
        }
        self.write_saved();
    }

    /// Fills the form with the saved host called `name`.
    pub fn edit(&mut self, name: &str) {
        if let Some(e) = self.saved.iter().find(|e| e.alias == name) {
            self.draft = Draft::of(e);
        }
    }

    fn write_saved(&self) {
        self.write("hosts", config::write(&self.saved));
    }

    fn write(&self, name: &str, text: String) {
        let Some(dir) = &self.dir else { return };
        let result = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(dir.join(name), text));
        if let Err(e) = result {
            eprintln!("lena: cannot write {}: {e}", dir.join(name).display());
        }
    }
}

/// The hosts in a recent-hosts file, one per line.
fn recent(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if !out.iter().any(|h| h == line) {
            out.push(line.to_string());
        }
    }
    out.truncate(RECENT);
    out
}

/// Hosts from every source, for scenes and tests.
#[cfg(any(test, feature = "tooling"))]
pub fn sample() -> Hosts {
    let entry = |alias: &str, hostname: Option<&str>, user: Option<&str>, port: Option<u16>| Entry {
        alias: alias.into(),
        hostname: hostname.map(Into::into),
        user: user.map(Into::into),
        port,
    };
    Hosts {
        saved: vec![
            entry("web-1", Some("10.0.4.12"), Some("deploy"), Some(2222)),
            entry("staging", Some("staging.example.com"), Some("ops"), None),
        ],
        config: vec![
            entry("github.com", None, Some("git"), None),
            entry("db-prod", Some("10.0.9.4"), Some("admin"), None),
            entry("forge", Some("git.example.com"), Some("git"), None),
        ],
        recent: vec!["web-1".into(), "build-box".into()],
        tailnet: Some(tailscale::sample()),
        ports: HashMap::from([("nas".into(), true), ("phone".into(), false)]),
        ..Hosts::default()
    }
}

#[cfg(test)]
mod tests;
