//! The hosts to connect to: the ones saved in Lena's settings (`~/.config/lena/hosts`,
//! in `ssh_config` format, the only file this writes), the concrete hosts of `~/.ssh/config`
//! (read, never written), the Tailscale peers, and the hosts recently reached over `ssh` in this
//! terminal (`~/.config/lena/recent-hosts`). A name listed by more than one source shows
//! once, from the first of them in that order.

pub mod config;
pub mod tailscale;

use std::path::{Path, PathBuf};

use config::Entry;
use rune::{TextEdit, Waker};
use tailscale::{Tailnet, Watcher};

/// How many recent hosts are kept.
const RECENT: usize = 12;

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
}

impl Host {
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
    pub draft: Draft,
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
            watcher: Watcher::start(wake),
        }
    }

    /// Takes Tailscale's latest answer; true when it changed.
    pub fn poll(&mut self) -> bool {
        match self.watcher.as_ref().and_then(Watcher::latest) {
            Some(tailnet) => {
                self.tailnet = tailnet;
                true
            }
            None => false,
        }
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
        ],
        recent: vec!["web-1".into(), "build-box".into()],
        tailnet: Some(tailscale::sample()),
        ..Hosts::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_merge_with_each_name_once_and_offline_tailnets_hidden() {
        let mut hosts = sample();
        let all = hosts.all();
        let names: Vec<(&str, Kind)> = all.iter().map(|h| (h.name.as_str(), h.kind)).collect();
        assert_eq!(
            names,
            [
                ("web-1", Kind::Saved),
                ("staging", Kind::Saved),
                ("github.com", Kind::Config),
                ("db-prod", Kind::Config),
                ("mini", Kind::Tailscale),
                ("nas", Kind::Tailscale),
                ("pi", Kind::Tailscale),
                ("build-box", Kind::Recent),
            ]
        );
        assert_eq!(all[6].online, Some(false));
        hosts.tailnet.as_mut().unwrap().state = "Stopped".into();
        assert!(hosts.all().iter().all(|h| h.kind != Kind::Tailscale));
    }

    #[test]
    fn each_kind_connects_its_own_way() {
        let all = sample().all();
        let argv = |name: &str| all.iter().find(|h| h.name == name).unwrap().argv().join(" ");
        assert_eq!(argv("web-1"), "ssh -p 2222 deploy@10.0.4.12");
        assert_eq!(argv("staging"), "ssh ops@staging.example.com");
        assert_eq!(argv("db-prod"), "ssh db-prod", "ssh applies the config itself");
        assert_eq!(argv("mini"), "ssh mini.tail1234.ts.net");
        assert_eq!(argv("build-box"), "ssh build-box");
        let detail = |name: &str| all.iter().find(|h| h.name == name).unwrap().detail();
        assert_eq!(detail("web-1"), "deploy@10.0.4.12:2222");
        assert_eq!(detail("build-box"), "recent");
    }

    #[test]
    fn recent_hosts_move_to_the_front_once() {
        let mut hosts = Hosts::default();
        assert!(hosts.remember("a"));
        assert!(hosts.remember("b"));
        assert!(!hosts.remember("b"), "already the most recent");
        assert!(hosts.remember("a"));
        assert_eq!(hosts.recent, ["a", "b"]);
        for i in 0..20 {
            hosts.remember(&format!("h{i}"));
        }
        assert_eq!(hosts.recent.len(), RECENT);
        assert_eq!(recent("x\n\ny\nx\n"), ["x", "y"]);
    }

    #[test]
    fn the_form_adds_edits_and_removes_saved_hosts() {
        let mut hosts = Hosts::default();
        hosts.draft.name = TextEdit::new("box");
        hosts.draft.port = TextEdit::new("http");
        assert!(!hosts.save_draft());
        assert!(hosts.draft.error.as_deref().unwrap().contains("port"));
        hosts.draft.port = TextEdit::new("2200");
        hosts.draft.hostname = TextEdit::new(" 10.0.0.5 ");
        assert!(hosts.save_draft());
        assert_eq!(hosts.saved[0].hostname.as_deref(), Some("10.0.0.5"));
        assert_eq!(hosts.draft.editing, None, "the form empties after a save");
        hosts.draft.name = TextEdit::new("box");
        assert!(!hosts.save_draft(), "the name is taken");
        hosts.edit("box");
        hosts.draft.user = TextEdit::new("me");
        assert!(hosts.save_draft());
        assert_eq!(hosts.saved.len(), 1);
        assert_eq!(hosts.saved[0].user.as_deref(), Some("me"));
        hosts.remove("box");
        assert!(hosts.saved.is_empty());
    }
}
