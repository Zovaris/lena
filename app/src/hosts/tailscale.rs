//! The tailnet as `tailscale status --json` describes it: its name, whether this machine is
//! connected, and each peer with its address and whether it is online. A background thread asks
//! the CLI every half minute; the CLI is looked for on the path, in Homebrew's folders and inside
//! the Mac app (in `/Applications` or `~/Applications`), which is told to act as the CLI, and a call that hangs (tailscaled stuck, say) is cut off after a few seconds, so
//! nothing ever waits on it in the UI.

use std::ffi::OsStr;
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

/// The tailnet in `tailscale status --json` output; `None` when it is not that. Anything before
/// the JSON object (a version warning some builds print on stdout) is skipped.
pub fn parse(json: &str) -> Option<Tailnet> {
    let v: Value = serde_json::from_str(&json[json.find('{')?..]).ok()?;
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

/// Why there is no tailnet to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Absence {
    /// No Tailscale CLI was found: not on the path, not in Homebrew's folders, not in a Mac app.
    NotInstalled,
    /// The CLI was found but gave no status: tailscaled not running, the call failed or hung.
    Failed,
}

/// What one look at Tailscale found.
pub type Lookup = Result<Tailnet, Absence>;

/// The places the CLI is looked for after the path, in order: Homebrew's folders (Apple silicon,
/// then Intel; the standalone Mac app also links its CLI into `/usr/local/bin`), then the Mac app
/// in `/Applications` and in `~/Applications`. Both Mac apps, the standalone one
/// (`io.tailscale.ipn.macsys`) and the App Store one (`io.tailscale.ipn.macos`), answer CLI
/// calls through the executable inside the bundle when run with [`BE_CLI`].
pub fn candidates(path: Option<&OsStr>, home: Option<&Path>) -> Vec<PathBuf> {
    const APP_CLI: &str = "Applications/Tailscale.app/Contents/MacOS/Tailscale";
    let mut out: Vec<PathBuf> = path
        .into_iter()
        .flat_map(std::env::split_paths)
        .filter(|d| d.is_absolute())
        .map(|d| d.join("tailscale"))
        .collect();
    out.extend(
        ["/opt/homebrew/bin/tailscale", "/usr/local/bin/tailscale"]
            .into_iter()
            .map(PathBuf::from),
    );
    out.push(Path::new("/").join(APP_CLI));
    out.extend(home.map(|h| h.join(APP_CLI)));
    out
}

/// Where the Tailscale CLI is: the first of [`candidates`] that exists. A Finder- or Dock-launched
/// app's `PATH` is only `/usr/bin:/bin:/usr/sbin:/sbin`, so the fixed places matter.
pub fn locate(path: Option<&OsStr>, home: Option<&Path>) -> Option<PathBuf> {
    candidates(path, home).into_iter().find(|p| p.is_file())
}

/// The CLI as this process finds it, from its own `PATH` and home folder.
pub fn cli() -> Option<PathBuf> {
    locate(std::env::var_os("PATH").as_deref(), crate::tab::home().as_deref())
}

/// The variable that makes the Mac app's executable act as the CLI. Without it the executable
/// guesses from the environment (`TERM`, `SHLVL`, `PS1` and the like), and a call from an app
/// started in the Finder looks to it like a launch of the GUI, so it prints nothing.
pub const BE_CLI: (&str, &str) = ("TAILSCALE_BE_CLI", "1");

/// A call to `cli` with `args`, set up to act as the CLI whichever binary `cli` is.
pub fn command(cli: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(cli);
    c.args(args).env(BE_CLI.0, BE_CLI.1).stdin(Stdio::null());
    c
}

/// Runs `cli` with `args`, giving up after [`TIMEOUT`]; its stdout and stderr, whatever its exit
/// status (a client newer than tailscaled warns on stderr, and `status` exits non-zero while
/// logged out yet still prints the JSON). `None` when it could not start or hung.
pub fn output(cli: &Path, args: &[&str]) -> Option<(String, String)> {
    let mut child = command(cli, args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let (mut stdout, mut stderr) = (child.stdout.take()?, child.stderr.take()?);
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let err = std::thread::spawn(move || {
            let mut err = String::new();
            let _ = std::io::Read::read_to_string(&mut stderr, &mut err);
            err
        });
        let mut out = String::new();
        let _ = std::io::Read::read_to_string(&mut stdout, &mut out);
        let _ = tx.send((out, err.join().unwrap_or_default()));
    });
    match rx.recv_timeout(TIMEOUT) {
        Ok(got) => {
            let _ = child.wait();
            Some(got)
        }
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            None
        }
    }
}

/// The tailnet from a status call's stdout and stderr; a failure says why on Lena's stderr.
pub fn read_status(cli: &Path, got: Option<(String, String)>) -> Lookup {
    let (out, err) = got.unwrap_or_default();
    parse(&out).ok_or_else(|| {
        let why = err.trim();
        let why = if why.is_empty() { "no output" } else { why };
        eprintln!("lena: {} status --json gave no status: {why}", cli.display());
        Absence::Failed
    })
}

/// Runs `cli status --json`.
pub fn status(cli: &Path) -> Lookup {
    read_status(cli, output(cli, &["status", "--json"]))
}

/// Looks for the CLI and asks it for the status.
pub fn lookup() -> Lookup {
    cli().ok_or(Absence::NotInstalled).and_then(|cli| status(&cli))
}

/// This machine's Tailscale IPv4 address from `tailscale ip -4`, when the CLI answers.
pub fn ip() -> Option<String> {
    let (out, _) = output(&cli()?, &["ip", "-4"])?;
    out.lines().map(str::trim).find(|l| l.contains('.')).map(str::to_string)
}

/// The UI side of the thread that asks the CLI.
pub struct Watcher {
    rx: Receiver<Lookup>,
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
                    let now = lookup();
                    if last.as_ref() != Some(&now) {
                        if tx.send(now.clone()).is_err() {
                            return;
                        }
                        wake();
                        last = Some(now);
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

    /// The latest answer, if a new one arrived.
    pub fn latest(&self) -> Option<Lookup> {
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
    fn a_version_warning_and_a_failed_exit_still_give_the_tailnet() {
        let warned = format!("Warning: client version \"1.106.7\" != tailscaled server version \"1.106.6\"\n{STATUS}");
        assert_eq!(parse(&warned), parse(STATUS), "a warning on stdout is skipped");
        let warning = "Warning: client version \"1.106.7\" != tailscaled server version \"1.106.6\"\n";
        let got = read_status(Path::new("tailscale"), Some((STATUS.into(), warning.into())));
        assert_eq!(got.map(|t| t.peers.len()), Ok(3), "a warning on stderr changes nothing");
        assert_eq!(
            read_status(Path::new("tailscale"), Some(("".into(), "failed to connect".into()))),
            Err(Absence::Failed)
        );
        assert_eq!(
            read_status(Path::new("tailscale"), None),
            Err(Absence::Failed),
            "it hung"
        );
    }

    /// A fake CLI that warns on stderr, prints the status and exits non-zero, as a CLI newer than
    /// tailscaled does when logged out; it only answers when told to act as the CLI.
    #[test]
    fn the_cli_is_read_whatever_its_exit_and_told_to_be_the_cli() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("lena-ts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let json = dir.join("status.json");
        std::fs::write(&json, STATUS).unwrap();
        let cli = dir.join("tailscale");
        std::fs::write(
            &cli,
            format!(
                "#!/bin/sh\n[ \"$TAILSCALE_BE_CLI\" = 1 ] || exit 3\necho 'Warning: client version mismatch' >&2\ncat '{}'\nexit 1\n",
                json.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
        let got = status(&cli);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(got.map(|t| t.name), Ok("me@example.com".to_string()));
    }

    #[test]
    fn the_cli_is_looked_for_on_the_path_then_homebrew_then_both_app_folders() {
        let home = Path::new("/Users/me");
        let c = candidates(Some(OsStr::new("/usr/bin:relative:/opt/x/bin")), Some(home));
        let c: Vec<&str> = c.iter().map(|p| p.to_str().unwrap()).collect();
        assert_eq!(
            c,
            [
                "/usr/bin/tailscale",
                "/opt/x/bin/tailscale",
                "/opt/homebrew/bin/tailscale",
                "/usr/local/bin/tailscale",
                "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
                "/Users/me/Applications/Tailscale.app/Contents/MacOS/Tailscale",
            ],
            "a Finder PATH lacks Homebrew, so the fixed places follow it"
        );
        let dir = std::env::temp_dir().join(format!("lena-ts-home-{}", std::process::id()));
        let app = dir.join("Applications/Tailscale.app/Contents/MacOS");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("Tailscale"), "").unwrap();
        let found = candidates(Some(OsStr::new("/nonexistent")), Some(&dir))
            .into_iter()
            .filter(|p| p.starts_with(&dir) || p.starts_with("/nonexistent"))
            .find(|p| p.is_file());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(found, Some(app.join("Tailscale")), "the app in ~/Applications");
    }

    #[test]
    fn a_missing_cli_is_none_and_a_failing_one_is_no_tailnet() {
        assert_eq!(
            locate(Some(OsStr::new("/nonexistent")), None).filter(|p| p.starts_with("/nonexistent")),
            None
        );
        assert_eq!(status(Path::new("/usr/bin/false")), Err(Absence::Failed));
        assert_eq!(status(Path::new("/nonexistent/tailscale")), Err(Absence::Failed));
    }
}
