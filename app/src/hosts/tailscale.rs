//! The tailnet as `tailscale status --json` describes it: its name, whether this machine is
//! connected, and each peer with its address and whether it is online. A background thread asks
//! the CLI every half minute; the CLI is looked for on the path, in Homebrew's folders and inside
//! the Mac app, and a call that hangs (tailscaled stuck, say) is cut off after a few seconds, so
//! nothing ever waits on it in the UI.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use rune::Waker;
use serde_json::Value;

/// How often the CLI is asked.
const PERIOD: Duration = Duration::from_secs(30);
/// How long one call may take before it is given up on.
const TIMEOUT: Duration = Duration::from_secs(4);

/// The tailnet, as the last status call saw it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tailnet {
    /// The tailnet's name, such as `me@example.com` or `example.ts.net`.
    pub name: String,
    /// `Running`, `Stopped`, `NeedsLogin`, `Starting` and the like.
    pub state: String,
    /// This machine's Tailscale IPv4 address.
    pub ip: Option<String>,
    /// The other machines, online ones first, each group by name.
    pub peers: Vec<Peer>,
}

/// Another machine on the tailnet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Peer {
    /// Its host name, as `tailscale status` lists it.
    pub name: String,
    /// Its MagicDNS name without the trailing dot, when MagicDNS gives it one.
    pub dns: Option<String>,
    /// Its Tailscale IPv4 address.
    pub ip: Option<String>,
    pub online: bool,
    pub os: String,
    /// Whether it runs Tailscale SSH, which `status` shows by listing its SSH host keys.
    pub ssh: bool,
}

impl Tailnet {
    /// Whether this machine is connected to the tailnet.
    pub fn connected(&self) -> bool {
        self.state == "Running"
    }

    /// How many peers are online.
    pub fn online(&self) -> usize {
        self.peers.iter().filter(|p| p.online).count()
    }

    /// The state in a few words.
    pub fn state_label(&self) -> &'static str {
        match self.state.as_str() {
            "Running" => crate::t!("hosts.tailscale.connected"),
            "Stopped" => crate::t!("hosts.tailscale.stopped"),
            "NeedsLogin" | "NeedsMachineAuth" => crate::t!("hosts.tailscale.needs-login"),
            "Starting" => crate::t!("hosts.tailscale.starting"),
            _ => crate::t!("hosts.tailscale.offline"),
        }
    }
}

impl Peer {
    /// What `ssh` is given to reach it: the MagicDNS name, else the address, else its name.
    pub fn target(&self) -> String {
        self.dns
            .clone()
            .or_else(|| self.ip.clone())
            .unwrap_or_else(|| self.name.clone())
    }
}

/// The tailnet in `tailscale status --json` output; `None` when it is not that.
pub fn parse(json: &str) -> Option<Tailnet> {
    let v: Value = serde_json::from_str(json).ok()?;
    let state = v.get("BackendState")?.as_str()?.to_string();
    let suffix = v
        .get("MagicDNSSuffix")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let name = v
        .pointer("/CurrentTailnet/Name")
        .and_then(Value::as_str)
        .or(suffix)
        .unwrap_or_default()
        .to_string();
    let mut peers: Vec<Peer> = v
        .get("Peer")
        .and_then(Value::as_object)
        .map(|m| m.values().filter_map(peer).collect())
        .unwrap_or_default();
    peers.sort_by(|a, b| {
        b.online
            .cmp(&a.online)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Some(Tailnet {
        name,
        state,
        ip: v.get("Self").and_then(ipv4),
        peers,
    })
}

fn peer(v: &Value) -> Option<Peer> {
    let str_of = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default();
    let dns = str_of("DNSName").trim_end_matches('.');
    let name = match str_of("HostName") {
        "" => dns.split('.').next().unwrap_or_default(),
        n => n,
    };
    if name.is_empty() {
        return None;
    }
    Some(Peer {
        name: name.to_string(),
        dns: (!dns.is_empty()).then(|| dns.to_string()),
        ip: ipv4(v),
        online: v.get("Online").and_then(Value::as_bool).unwrap_or(false),
        os: str_of("OS").to_string(),
        ssh: v
            .get("sshHostKeys")
            .and_then(Value::as_array)
            .is_some_and(|keys| !keys.is_empty()),
    })
}

fn ipv4(v: &Value) -> Option<String> {
    v.get("TailscaleIPs")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .find(|ip| ip.contains('.'))
        .map(str::to_string)
}

/// Where the Tailscale CLI is: on `path` (a `PATH` value), in Homebrew's folders, or inside the
/// Mac app, which answers CLI calls too.
pub fn locate(path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    let on_path = path
        .into_iter()
        .flat_map(std::env::split_paths)
        .map(|d| d.join("tailscale"));
    let known = [
        "/opt/homebrew/bin/tailscale",
        "/usr/local/bin/tailscale",
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
    ]
    .into_iter()
    .map(PathBuf::from);
    on_path.chain(known).find(|p| p.is_file())
}

/// Runs `cli status --json`, giving up after [`TIMEOUT`]; `None` when it is not installed,
/// tailscaled is not running or the call hangs.
pub fn status(cli: &Path) -> Option<Tailnet> {
    let mut child = Command::new(cli)
        .args(["status", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut out = String::new();
        let _ = std::io::Read::read_to_string(&mut stdout, &mut out);
        let _ = tx.send(out);
    });
    let out = match rx.recv_timeout(TIMEOUT) {
        Ok(out) => out,
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
    };
    let _ = child.wait();
    parse(&out)
}

/// The UI side of the thread that asks the CLI.
pub struct Watcher {
    rx: Receiver<Option<Tailnet>>,
    /// Pauses (`true`) and resumes the thread; dropped with the watcher, which ends it.
    pause: Sender<bool>,
}

impl Watcher {
    /// Starts asking; `wake` is called whenever an answer differs from the last one.
    pub fn start(wake: Waker) -> Option<Self> {
        let (tx, rx) = channel();
        let (pause, paused) = channel::<bool>();
        std::thread::Builder::new()
            .name("tailscale".into())
            .spawn(move || {
                let mut last = None;
                loop {
                    let cli = locate(std::env::var_os("PATH").as_deref());
                    let now = cli.as_deref().and_then(status);
                    if now != last {
                        if tx.send(now.clone()).is_err() {
                            return;
                        }
                        wake();
                        last = now;
                    }
                    match paused.recv_timeout(PERIOD) {
                        Err(RecvTimeoutError::Timeout) | Ok(false) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                        // Paused, it waits for the word to go on and asks again at once.
                        Ok(true) => loop {
                            match paused.recv() {
                                Ok(true) => {}
                                Ok(false) => break,
                                Err(_) => return,
                            }
                        },
                    }
                }
            })
            .ok()?;
        Some(Watcher { rx, pause })
    }

    /// Stops asking while `paused`, and asks again right away when it ends.
    pub fn pause(&self, paused: bool) {
        let _ = self.pause.send(paused);
    }

    /// The latest answer, if a new one arrived: `Some(None)` when Tailscale went away.
    pub fn latest(&self) -> Option<Option<Tailnet>> {
        self.rx.try_iter().last()
    }
}

/// A tailnet for scenes and tests.
#[cfg(any(test, feature = "tooling"))]
pub fn sample() -> Tailnet {
    let peer = |name: &str, ip: &str, online: bool, os: &str, ssh: bool| Peer {
        name: name.into(),
        dns: Some(format!("{name}.tail1234.ts.net")),
        ip: Some(ip.into()),
        online,
        os: os.into(),
        ssh,
    };
    Tailnet {
        name: "me@example.com".into(),
        state: "Running".into(),
        ip: Some("100.101.7.42".into()),
        peers: vec![
            peer("mini", "100.88.12.3", true, "macOS", true),
            peer("nas", "100.92.40.17", true, "linux", false),
            peer("phone", "100.77.2.8", true, "iOS", false),
            peer("pi", "100.71.5.9", false, "linux", false),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS: &str = r#"{
      "Version": "1.80.0",
      "BackendState": "Running",
      "MagicDNSSuffix": "tail1234.ts.net",
      "CurrentTailnet": {"Name": "me@example.com", "MagicDNSSuffix": "tail1234.ts.net", "MagicDNSEnabled": true},
      "Self": {"HostName": "laptop", "DNSName": "laptop.tail1234.ts.net.", "TailscaleIPs": ["100.101.7.42", "fd7a:115c:a1e0::1"], "Online": true},
      "Peer": {
        "nodekey:1": {"HostName": "pi", "DNSName": "pi.tail1234.ts.net.", "OS": "linux", "TailscaleIPs": ["fd7a::2", "100.71.5.9"], "Online": false},
        "nodekey:2": {"HostName": "Mini", "DNSName": "mini.tail1234.ts.net.", "OS": "macOS", "TailscaleIPs": ["100.88.12.3"], "Online": true, "sshHostKeys": ["ssh-ed25519 AAAA"]},
        "nodekey:3": {"HostName": "", "DNSName": "nas.tail1234.ts.net.", "OS": "linux", "TailscaleIPs": ["100.92.40.17"], "Online": true},
        "nodekey:4": {"HostName": "", "DNSName": "", "TailscaleIPs": []}
      }
    }"#;

    #[test]
    fn status_gives_the_tailnet_and_its_peers_online_first() {
        let t = parse(STATUS).unwrap();
        assert_eq!(t.name, "me@example.com");
        assert!(t.connected());
        assert_eq!(t.ip.as_deref(), Some("100.101.7.42"));
        let names: Vec<(&str, bool)> = t.peers.iter().map(|p| (p.name.as_str(), p.online)).collect();
        assert_eq!(names, [("Mini", true), ("nas", true), ("pi", false)]);
        assert_eq!(t.online(), 2);
        assert_eq!(
            t.peers[2].ip.as_deref(),
            Some("100.71.5.9"),
            "the IPv4 address, not the IPv6 one"
        );
        assert_eq!(t.peers[0].target(), "mini.tail1234.ts.net");
        let ssh: Vec<bool> = t.peers.iter().map(|p| p.ssh).collect();
        assert_eq!(
            ssh,
            [true, false, false],
            "only peers listing SSH host keys run Tailscale SSH"
        );
    }

    #[test]
    fn a_stopped_tailnet_and_an_old_cli_without_current_tailnet() {
        let t = parse(r#"{"BackendState": "Stopped", "MagicDNSSuffix": "tail9.ts.net", "Self": {}, "Peer": null}"#)
            .unwrap();
        assert_eq!(
            (t.name.as_str(), t.connected(), t.state_label()),
            ("tail9.ts.net", false, "stopped")
        );
        assert!(t.peers.is_empty());
        assert_eq!(t.ip, None);
    }

    #[test]
    fn anything_else_is_no_tailnet() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("failed to connect to local tailscaled"), None);
        assert_eq!(parse("{}"), None);
    }

    #[test]
    fn a_peer_without_dns_is_reached_by_address() {
        let p = Peer {
            name: "box".into(),
            ip: Some("100.64.0.9".into()),
            ..Peer::default()
        };
        assert_eq!(p.target(), "100.64.0.9");
    }

    #[test]
    fn a_missing_cli_is_none_and_a_failing_one_is_no_tailnet() {
        assert_eq!(
            locate(Some(std::ffi::OsStr::new("/nonexistent"))).filter(|p| p.starts_with("/nonexistent")),
            None
        );
        assert_eq!(status(Path::new("/usr/bin/false")), None);
    }
}
