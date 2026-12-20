//! "Check for updates" and "Install and Restart". A check compares the running version with
//! the latest GitHub release of the repository: it runs on its own thread, asks `gh` first (it
//! knows the user's login) and plain HTTPS through `curl` second, and never blocks the window.
//! Offline, rate limited or without either tool, it says so; a repository without releases is up
//! to date. A newer release can then be installed ([`install`]), only ever on a click.
//!
//! Besides the "Check for Updates…" action (the app menu, the palette, Settings ▸ General and the
//! help), the app checks on its own at launch, at most once a day (the time of the last check is
//! kept in `~/Library/Application Support/lena/update-checked`), unless `update-check = off`.
//! That check stays silent unless a newer release exists, and then shows the update banner.

pub mod install;
pub mod release;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rune::Waker;

pub use install::{Error, Event, Method, Step};
pub use release::Release;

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

/// Why a check found nothing out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// Neither `gh` nor HTTPS answered: offline, most likely.
    Offline,
    /// GitHub's API turned the request down for too many of them.
    RateLimited,
    /// Neither `gh` nor `curl` could be run.
    NoTools,
    /// GitHub answered something that is not a release.
    Unexpected,
}

impl Failure {
    pub fn message(self) -> &'static str {
        match self {
            Failure::Offline => crate::t!("update.failed"),
            Failure::RateLimited => crate::t!("update.rate-limited"),
            Failure::NoTools => crate::t!("update.no-tools"),
            Failure::Unexpected => crate::t!("update.unexpected"),
        }
    }
}

/// What a check answers: the latest release, `None` when the repository has none.
pub type Answer = Result<Option<Release>, Failure>;

/// Where the updater stands.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// The repository has no releases yet.
    NoReleases,
    /// A newer release.
    Available(Release),
    Failed(Failure),
    /// Installing `release`: the step it is at and the last lines `brew` printed.
    Installing {
        release: Release,
        step: Step,
        log: Vec<String>,
    },
    /// Installed; the app is quitting to start the new version.
    Restarting,
    /// Installing `release` failed; the running app is as it was.
    InstallFailed {
        release: Release,
        error: Error,
    },
}

/// How many lines of `brew`'s output the chrome keeps.
pub const LOG_LINES: usize = 4;

impl Status {
    /// One line about it, for the help overlay and the settings.
    pub fn message(&self) -> String {
        match self {
            Status::Idle => String::new(),
            Status::Checking => crate::t!("update.checking").into(),
            Status::UpToDate => crate::t!("update.up-to-date").into(),
            Status::NoReleases => crate::t!("update.no-releases").into(),
            Status::Available(r) => crate::t!("update.available", tag = r.tag),
            Status::Failed(f) => f.message().into(),
            Status::Installing { step, .. } => step.label().into(),
            Status::Restarting => crate::t!("update.restarting").into(),
            Status::InstallFailed { error, .. } => error.message(),
        }
    }

    /// The newer release it is about, if any.
    pub fn release(&self) -> Option<&Release> {
        match self {
            Status::Available(r) | Status::Installing { release: r, .. } | Status::InstallFailed { release: r, .. } => {
                Some(r)
            }
            _ => None,
        }
    }

    /// Whether a check or an install runs, so another must wait.
    pub fn busy(&self) -> bool {
        matches!(self, Status::Checking | Status::Installing { .. } | Status::Restarting)
    }
}

/// A check running on its own thread.
pub struct Check {
    rx: Receiver<Answer>,
}

impl Check {
    /// Starts a check; `wake` is called when it has an answer.
    pub fn start(wake: Option<Waker>) -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(latest());
            if let Some(wake) = wake {
                wake();
            }
        });
        Check { rx }
    }

    /// The answer, once there is one.
    pub fn result(&self) -> Option<Answer> {
        self.rx.try_recv().ok()
    }
}

/// What the window does after [`Updater::poll`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Poll {
    Same,
    Changed,
    /// The update is in place: quit and start the new version.
    Relaunch,
}

/// The updater: where it stands, when it last heard from GitHub, whether its banner shows, and
/// the check or install running.
#[derive(Default)]
pub struct Updater {
    pub status: Status,
    /// When the last check answered, in seconds since the epoch.
    pub checked: Option<u64>,
    /// Whether the banner about a newer release shows.
    pub banner: bool,
    /// The running check, and whether it is the silent daily one.
    check: Option<(Check, bool)>,
    install: Option<install::Install>,
}

impl Updater {
    /// The updater at launch, with the time of the last check.
    pub fn load() -> Updater {
        Updater {
            checked: last_checked(),
            ..Updater::default()
        }
    }

    /// Starts a check the user asked for, unless one or an install runs; a silent check already
    /// running speaks up instead.
    pub fn check(&mut self, wake: Option<Waker>) {
        if let Some((_, quiet)) = &mut self.check {
            *quiet = false;
            self.status = Status::Checking;
            return;
        }
        if self.status.busy() {
            return;
        }
        self.status = Status::Checking;
        self.check = Some((Check::start(wake), false));
    }

    /// Starts the silent daily check when it is due.
    pub fn check_daily(&mut self, wake: Option<Waker>) {
        if self.check.is_none()
            && let Some(check) = start_daily(wake)
        {
            self.check = Some((check, true));
        }
    }

    /// Takes a check's answer at `now`. A silent check only speaks up about a newer release (with
    /// the banner) and never replaces what a click showed.
    pub fn answer(&mut self, answer: Answer, quiet: bool, now: u64) {
        if answer.is_ok() {
            self.checked = Some(now);
        }
        if self.status.busy() && !matches!(self.status, Status::Checking) {
            return;
        }
        let status = verdict(VERSION, answer);
        if quiet {
            match status {
                Status::Available(_) => {
                    self.status = status;
                    self.banner = true;
                }
                Status::UpToDate | Status::NoReleases if self.status == Status::Idle => self.status = status,
                _ => {}
            }
        } else {
            self.status = status;
        }
    }

    /// Starts installing the newer release, which only a click does; `method` is how.
    pub fn install(&mut self, method: Result<Method, Error>, wake: Option<Waker>) {
        if let Some((release, method)) = self.begin(method) {
            self.install = Some(install::Install::start(release, method, wake));
        }
    }

    /// Moves to installing and says what to install how, or to the error when it cannot.
    fn begin(&mut self, method: Result<Method, Error>) -> Option<(Release, Method)> {
        let release = match &self.status {
            Status::Available(r) | Status::InstallFailed { release: r, .. } => r.clone(),
            _ => return None,
        };
        match method {
            Ok(method) => {
                self.status = Status::Installing {
                    release: release.clone(),
                    step: Step::default(),
                    log: Vec::new(),
                };
                Some((release, method))
            }
            Err(error) => {
                self.status = Status::InstallFailed { release, error };
                None
            }
        }
    }

    /// Takes an event of the running install; true when it finished well.
    fn event(&mut self, event: Event) -> bool {
        let Status::Installing { release, step, log } = &mut self.status else {
            return false;
        };
        match event {
            Event::Step(s) => *step = s,
            Event::Log(line) => {
                let line = line.trim().to_string();
                if !line.is_empty() {
                    log.push(line);
                    let over = log.len().saturating_sub(LOG_LINES);
                    log.drain(..over);
                }
            }
            Event::Done(Ok(())) => {
                self.status = Status::Restarting;
                return true;
            }
            Event::Done(Err(error)) => {
                let release = std::mem::take(release);
                self.status = Status::InstallFailed { release, error };
            }
        }
        false
    }

    /// Hides the banner until the next newer release.
    pub fn later(&mut self) {
        self.banner = false;
    }

    /// Takes what the running check or install has to say.
    pub fn poll(&mut self) -> Poll {
        let mut out = Poll::Same;
        if let Some(answer) = self.check.as_ref().and_then(|(c, _)| c.result()) {
            let (_, quiet) = self.check.take().unwrap_or_else(|| unreachable!());
            if answer.is_ok() {
                record_check();
            }
            self.answer(answer, quiet, now());
            out = Poll::Changed;
        }
        let events = self.install.as_ref().map(install::Install::events).unwrap_or_default();
        for event in events {
            out = Poll::Changed;
            if matches!(event, Event::Done(_)) {
                self.install = None;
            }
            if self.event(event) {
                return Poll::Relaunch;
            }
        }
        out
    }
}

/// How long ago `at` was, at `now`, both in seconds since the epoch: "just now", "5 min ago".
pub fn checked_label(at: u64, now: u64) -> String {
    let secs = now.saturating_sub(at);
    match secs {
        0..60 => crate::t!("update.checked.now").into(),
        60..3600 => crate::t!("update.checked.minutes", n = secs / 60),
        3600..86400 => crate::t!("update.checked.hours", n = secs / 3600),
        _ => crate::t!("update.checked.days", n = secs / 86400),
    }
}

/// How long the automatic check waits after the last one.
const DAILY: Duration = Duration::from_secs(24 * 60 * 60);

/// Whether Homebrew's cask folder for Lena exists.
fn cask_installed() -> bool {
    ["/opt/homebrew/Caskroom/lena", "/usr/local/Caskroom/lena"]
        .iter()
        .any(|d| Path::new(d).is_dir())
}

/// The commands that upgrade a copy by hand: Homebrew's, and the installer's.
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

/// Where the time of the last check is kept.
fn stamp_path() -> Option<PathBuf> {
    Some(crate::paths::home()?.join("Library/Application Support/lena/update-checked"))
}

fn last_checked() -> Option<u64> {
    std::fs::read_to_string(stamp_path()?).ok()?.trim().parse().ok()
}

/// Records that a check ran now.
fn record_check() {
    let Some(path) = stamp_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&path, now().to_string());
}

/// Whether the automatic check is due: the last one, in seconds since the epoch, was a day ago
/// or more (or never, or in the future).
fn due_at(now: u64, last: Option<u64>) -> bool {
    last.is_none_or(|last| last > now || now - last >= DAILY.as_secs())
}

/// Now, in seconds since the epoch.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Starts the once-a-day check when it is due and records that it ran; `None` when it is not due.
fn start_daily(wake: Option<Waker>) -> Option<Check> {
    if !due_at(now(), last_checked()) {
        return None;
    }
    record_check();
    Some(Check::start(wake))
}

/// The latest release: `Ok(None)` when the repository has none.
fn latest() -> Answer {
    let gh = Command::new("gh")
        .args(["release", "view", "--repo", REPO, "--json", "tagName,body,assets"])
        .stdin(Stdio::null())
        .output();
    let had_gh = gh.is_ok();
    if let Ok(out) = gh {
        let stderr = String::from_utf8_lossy(&out.stderr).to_lowercase();
        if out.status.success()
            && let Some(release) = Release::parse(&String::from_utf8_lossy(&out.stdout))
        {
            return Ok(Some(release));
        }
        if stderr.contains("release not found") {
            return Ok(None);
        }
    }
    let out = Command::new("curl")
        .args(["-sS", "--max-time", "10", "-H", "Accept: application/vnd.github+json"])
        .args(["-w", "\n%{http_code}", LATEST_URL])
        .stdin(Stdio::null())
        .output();
    let Ok(out) = out else {
        return Err(if had_gh { Failure::Offline } else { Failure::NoTools });
    };
    let body = String::from_utf8_lossy(&out.stdout);
    let (json, code) = body.rsplit_once('\n').unwrap_or(("", &body));
    classify(code.trim(), json)
}

/// What the REST API's answer `json` with HTTP status `code` says.
fn classify(code: &str, json: &str) -> Answer {
    match code {
        "200" => Release::parse(json).map(Some).ok_or(Failure::Unexpected),
        // A public repository without releases answers 404 too.
        "404" => Ok(None),
        "403" | "429" if json.to_lowercase().contains("rate limit") => Err(Failure::RateLimited),
        "" | "000" => Err(Failure::Offline),
        _ => Err(Failure::Unexpected),
    }
}

/// What a check found, running `current`, with `answer`.
pub fn verdict(current: &str, answer: Answer) -> Status {
    match answer {
        Err(f) => Status::Failed(f),
        Ok(None) => Status::NoReleases,
        Ok(Some(r)) if newer(&r.tag, current) => Status::Available(r),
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
mod tests;
