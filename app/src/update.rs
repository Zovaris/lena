//! "Check for updates": compares the running version with the latest GitHub release of the
//! repository. The check runs on its own thread, asks `gh` first (it knows the user's login,
//! which a private repository needs) and plain HTTPS through `curl` second, and never blocks the
//! window. Offline, it says it could not check; a repository without releases is up to date.

use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};

use rune::Waker;

/// The repository whose releases are checked, as `owner/name`: the one place it is written.
macro_rules! repo {
    () => {
        "Zovaris/terminal"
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
            Status::Checking => "Checking…".into(),
            Status::UpToDate => "Up to date".into(),
            Status::NoReleases => "Up to date (no releases yet)".into(),
            Status::Available(tag) => format!("{tag} is available"),
            Status::Failed => "Could not check; are you online?".into(),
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

/// Whether version `a` (`v1.2.3` or `1.2.3`) is newer than `b`.
fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> {
        v.trim_start_matches('v')
            .split(['-', '+'])
            .next()
            .unwrap_or("")
            .split('.')
            .map(|n| n.parse().unwrap_or(0))
            .collect()
    };
    let (a, b) = (parts(a), parts(b));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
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
