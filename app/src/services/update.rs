//! "Check for updates": compares the running version with the latest GitHub release of the
//! repository. The check runs on its own thread, asks `gh` first (it knows the user's login,
//! which a private repository needs) and plain HTTPS through `curl` second, and never blocks the
//! window. Offline, it says it could not check; a repository without releases is up to date.
//!
//! Besides the "Check for updates" action, the app checks on its own at launch, at most once a
//! day (the time of the last check is kept in `~/Library/Application Support/lena/update-checked`),
//! unless `update-check = off`. That check stays silent unless a newer release exists, and then
//! only shows a notice with the command that upgrades ([`upgrade_command`]).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rune::Waker;

/// The repository whose releases are checked, as `owner/name`: the one place it is written.
macro_rules! repo {
    () => {
        "Zovaris/lena"
    };
}

/// The repository whose releases are checked, as `gh --repo` takes it.
pub const REPO: &str = repo!();

/// The GitHub API address of [`REPO`]'s latest release, for the HTTPS fallback.
const LATEST_URL: &str = concat!("https://api.github.com/repos/", repo!(), "/releases/latest");

/// The running version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where a check stands.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// The repository has no releases yet.
    NoReleases,
    /// A newer release, by its tag.
    Available(String),
    /// Neither `gh` nor HTTPS answered: offline, or not signed in.
    Failed,
}

impl Status {
    /// What the help overlay says about it.
    pub fn message(&self) -> String {
        match self {
            Status::Idle => String::new(),
            Status::Checking => crate::t!("update.checking").into(),
            Status::UpToDate => crate::t!("update.up-to-date").into(),
            Status::NoReleases => crate::t!("update.no-releases").into(),
            Status::Available(tag) => crate::t!("update.available", tag = tag, command = upgrade_command()),
            Status::Failed => crate::t!("update.failed").into(),
        }
    }
}

/// A check running on its own thread.
pub struct Check {
    rx: Receiver<Status>,
}

impl Check {
    /// Starts a check; `wake` is called when it has an answer.
    pub fn start(wake: Option<Waker>) -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(verdict(VERSION, latest()));
            if let Some(wake) = wake {
                wake();
            }
        });
        Check { rx }
    }

    /// The answer, once there is one.
    pub fn result(&self) -> Option<Status> {
        self.rx.try_recv().ok()
    }
}

/// How long the automatic check waits after the last one.
const DAILY: Duration = Duration::from_secs(24 * 60 * 60);

/// The command that upgrades this copy: Homebrew's when the cask installed it, else the installer.
pub fn upgrade_command() -> &'static str {
    let exe = std::env::current_exe().unwrap_or_default();
    let caskroom = ["/opt/homebrew/Caskroom/lena", "/usr/local/Caskroom/lena"];
    if from_brew(&exe, caskroom.iter().any(|d| Path::new(d).is_dir())) {
        BREW_UPGRADE
    } else {
        SCRIPT_UPGRADE
    }
}

const BREW_UPGRADE: &str = "brew upgrade --cask lena";
const SCRIPT_UPGRADE: &str = concat!(
    "curl -fsSL https://raw.githubusercontent.com/",
    repo!(),
    "/main/install.sh | sh"
);

/// Whether the app at `exe` came from Homebrew: it runs from a Homebrew prefix, or the cask's
/// folder exists (`brew install --cask` moves the app itself to `/Applications`).
fn from_brew(exe: &Path, caskroom: bool) -> bool {
    let exe = exe.to_string_lossy();
    caskroom
        || exe.contains("/Caskroom/")
        || exe.starts_with("/opt/homebrew/")
        || exe.starts_with("/usr/local/Homebrew/")
}

/// Where the time of the last automatic check is kept.
fn stamp_path() -> Option<PathBuf> {
    Some(crate::paths::home()?.join("Library/Application Support/lena/update-checked"))
}

/// Whether the automatic check is due: the last one, in seconds since the epoch, was a day ago
/// or more (or never, or in the future).
fn due_at(now: u64, last: Option<u64>) -> bool {
    last.is_none_or(|last| last > now || now - last >= DAILY.as_secs())
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Starts the once-a-day check when it is due and records that it ran; `None` when it is not due.
pub fn start_daily(wake: Option<Waker>) -> Option<Check> {
    let path = stamp_path()?;
    let last = std::fs::read_to_string(&path).ok().and_then(|t| t.trim().parse().ok());
    if !due_at(now(), last) {
        return None;
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&path, now().to_string());
    Some(Check::start(wake))
}

/// The notice the automatic check shows: only for a newer release, so offline and up to date stay
/// silent.
pub fn notice(status: &Status) -> Option<String> {
    match status {
        Status::Available(tag) => Some(crate::t!("update.notice", tag = tag, command = upgrade_command())),
        _ => None,
    }
}

/// The latest release's tag: `Ok(None)` when the repository has none, `Err` when neither way
/// answered.
fn latest() -> Result<Option<String>, ()> {
    let gh = Command::new("gh")
        .args(["release", "view", "--repo", REPO, "--json", "tagName", "-q", ".tagName"])
        .stdin(Stdio::null())
        .output();
    if let Ok(out) = gh {
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).to_lowercase();
        if out.status.success() && !stdout.is_empty() {
            return Ok(Some(stdout));
        }
        if stderr.contains("release not found") {
            return Ok(None);
        }
    }
    let out = Command::new("curl")
        .args(["-sS", "--max-time", "10", "-w", "\n%{http_code}", LATEST_URL])
        .stdin(Stdio::null())
        .output()
        .map_err(|_| ())?;
    let body = String::from_utf8_lossy(&out.stdout);
    let (json, code) = body.rsplit_once('\n').ok_or(())?;
    match code.trim() {
        "200" => tag_name(json).map(Some).ok_or(()),
        // A public repository without releases answers 404 too.
        "404" => Ok(None),
        _ => Err(()),
    }
}

/// The `tag_name` of a GitHub release as JSON.
fn tag_name(json: &str) -> Option<String> {
    let rest = &json[json.find("\"tag_name\"")? + "\"tag_name\"".len()..];
    let rest = rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_string())
}

/// What a check found, running `current` with the latest release `latest`.
pub fn verdict(current: &str, latest: Result<Option<String>, ()>) -> Status {
    match latest {
        Err(()) => Status::Failed,
        Ok(None) => Status::NoReleases,
        Ok(Some(tag)) if newer(&tag, current) => Status::Available(tag),
        Ok(Some(_)) => Status::UpToDate,
    }
}

/// Whether version `a` (`v1.2.3` or `1.2.3`) is newer than `b`, by semver precedence: numbers
/// compare numerically, a pre-release (`1.2.3-rc.1`) is older than its release, and build
/// metadata (`+…`) is ignored.
fn newer(a: &str, b: &str) -> bool {
    use std::cmp::Ordering;
    fn split(v: &str) -> (Vec<u64>, Option<&str>) {
        let v = v.trim().trim_start_matches('v');
        let v = v.split('+').next().unwrap_or("");
        let (core, pre) = match v.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (v, None),
        };
        (core.split('.').map(|n| n.parse().unwrap_or(0)).collect(), pre)
    }
    fn ident(x: &str, y: &str) -> Ordering {
        match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(x), Ok(y)) => x.cmp(&y),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => x.cmp(y),
        }
    }
    let ((a, pa), (b, pb)) = (split(a), split(b));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    match (pa, pb) {
        (None, Some(_)) => true,
        (None, None) | (Some(_), None) => false,
        (Some(pa), Some(pb)) => {
            let (xs, ys): (Vec<_>, Vec<_>) = (pa.split('.').collect(), pb.split('.').collect());
            for (x, y) in xs.iter().zip(&ys) {
                match ident(x, y) {
                    Ordering::Equal => continue,
                    o => return o == Ordering::Greater,
                }
            }
            xs.len() > ys.len()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ways_ask_about_the_same_repository() {
        let (owner, name) = REPO.split_once('/').expect("owner/name");
        assert!(!owner.is_empty() && !name.is_empty() && !name.contains('/'));
        assert_eq!(
            LATEST_URL,
            format!("https://api.github.com/repos/{REPO}/releases/latest")
        );
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("v0.2.0", "0.1.9"));
        assert!(newer("1.10.0", "1.9.3"));
        assert!(!newer("v0.1.0", "0.1.0"));
        assert!(!newer("0.1", "0.1.0"));
        assert!(!newer("v0.0.9", "0.1.0"));
    }

    #[test]
    fn pre_releases_come_before_their_release() {
        assert!(newer("0.2.0", "0.2.0-rc.1"));
        assert!(!newer("0.2.0-rc.1", "0.2.0"));
        assert!(newer("0.2.0-rc.2", "0.2.0-rc.1"));
        assert!(newer("0.2.0-rc.10", "0.2.0-rc.9"));
        assert!(newer("0.2.0-beta", "0.2.0-alpha"));
        assert!(newer("0.2.0-alpha.1", "0.2.0-alpha"));
        assert!(newer("0.2.0-rc.1", "0.1.9"));
        assert!(!newer("0.1.0+build.5", "0.1.0"));
    }

    #[test]
    fn the_automatic_check_runs_at_most_once_a_day() {
        let day = DAILY.as_secs();
        assert!(due_at(10 * day, None));
        assert!(!due_at(10 * day, Some(10 * day - 60)));
        assert!(due_at(10 * day, Some(9 * day)));
        assert!(
            due_at(10 * day, Some(11 * day)),
            "a clock set back does not stop it for good"
        );
    }

    #[test]
    fn homebrew_installs_upgrade_through_brew() {
        assert!(from_brew(
            Path::new("/opt/homebrew/Caskroom/lena/0.1.0/Lena.app/Contents/MacOS/lena"),
            false
        ));
        assert!(from_brew(Path::new("/Applications/Lena.app/Contents/MacOS/lena"), true));
        assert!(!from_brew(
            Path::new("/Applications/Lena.app/Contents/MacOS/lena"),
            false
        ));
        assert!(SCRIPT_UPGRADE.contains("Zovaris/lena/main/install.sh"));
    }

    #[test]
    fn only_a_newer_release_makes_a_notice() {
        assert!(notice(&Status::Available("v0.2.0".into())).is_some_and(|n| n.contains("v0.2.0")));
        for quiet in [Status::Failed, Status::UpToDate, Status::NoReleases] {
            assert_eq!(notice(&quiet), None);
        }
    }

    #[test]
    fn the_verdict_covers_no_releases_and_offline() {
        assert_eq!(
            verdict("0.1.0", Ok(Some("v0.2.0".into()))),
            Status::Available("v0.2.0".into())
        );
        assert_eq!(verdict("0.2.0", Ok(Some("v0.2.0".into()))), Status::UpToDate);
        assert_eq!(verdict("0.2.0", Ok(None)), Status::NoReleases);
        assert_eq!(verdict("0.2.0", Err(())), Status::Failed);
        assert!(Status::NoReleases.message().contains("no releases yet"));
    }

    #[test]
    fn the_tag_comes_out_of_the_release_json() {
        let json = r#"{"url": "x", "tag_name" : "v1.4.0", "name": "1.4"}"#;
        assert_eq!(tag_name(json).as_deref(), Some("v1.4.0"));
        assert_eq!(tag_name("{}"), None);
    }
}
