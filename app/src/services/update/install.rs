//! "Install and Restart": puts a newer release in place of the running app, on its own thread.
//!
//! The copy Homebrew's cask installed is upgraded by `brew upgrade --cask lena`, so the cask's
//! records stay true; `brew` is looked for where Homebrew puts it, as an app opened from the
//! Finder has neither in its `PATH`. Any other copy, even beside a cask, is replaced the way
//! `install.sh` installs it: the zip is downloaded with `curl` into a temporary folder, checked
//! against the release's `checksums.txt`, unpacked with `ditto`, signed ad hoc and cleared of
//! quarantine, then swapped for the running bundle: the old one moves aside, the new one moves in, and the old one goes
//! only once the new one is there; when the new one cannot move in, the old one moves back.
//! The window then restarts the app, at once when that ends nothing and else when the user says so
//! (see `app/restart.rs`). Until then this process keeps running from the files it opened, which
//! stay on disk for as long as it does, whatever took their place.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};

use rune::Waker;

use super::release::{self, Release};

/// How the running copy is updated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Method {
    /// `brew upgrade --cask lena`, with the Homebrew at `prefix`, whose cask installed `bundle`.
    Brew { prefix: PathBuf, bundle: PathBuf },
    /// Replace the bundle at this path (`…/Lena.app`).
    Bundle(PathBuf),
}

/// Where Homebrew lives on Apple silicon and on Intel Macs.
const PREFIXES: [&str; 2] = ["/opt/homebrew", "/usr/local"];

/// The method for the running app.
pub fn method() -> Result<Method, Error> {
    let exe = std::env::current_exe().map_err(|_| Error::NotBundle)?;
    method_for(&exe, &PREFIXES.map(Path::new))
}

/// The method for the app at `exe`: through `brew` when the cask of a Homebrew in `prefixes`
/// installed this very copy, else by replacing its bundle; `Err` when it runs from no bundle
/// (`cargo run`).
pub fn method_for(exe: &Path, prefixes: &[&Path]) -> Result<Method, Error> {
    let bundle = bundle_of(exe).ok_or(Error::NotBundle)?;
    let prefix = prefixes
        .iter()
        .find(|p| p.join("bin/brew").is_file() && cask_owns(p, &bundle));
    Ok(match prefix {
        Some(prefix) => Method::Brew {
            prefix: prefix.to_path_buf(),
            bundle,
        },
        None => Method::Bundle(bundle),
    })
}

/// The versions of the Lena cask the Homebrew at `prefix` has, each a folder in its Caskroom.
fn cask_versions(prefix: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(prefix.join("Caskroom/lena")) else {
        return Vec::new();
    };
    entries.flatten().map(|e| e.path()).collect()
}

/// Whether the cask of the Homebrew at `prefix` installed `bundle`: it moves the app out (to
/// `/Applications`, or wherever `--appdir` says) and leaves a link to it in the Caskroom.
fn cask_owns(prefix: &Path, bundle: &Path) -> bool {
    let Ok(bundle) = bundle.canonicalize() else {
        return false;
    };
    cask_versions(prefix)
        .iter()
        .any(|v| v.join("Lena.app").canonicalize().is_ok_and(|app| app == bundle))
}

/// Whether the Homebrew at `prefix` counts `release`, or a later one, as installed already.
fn cask_records(prefix: &Path, release: &Release) -> bool {
    cask_versions(prefix)
        .iter()
        .filter_map(|v| v.file_name()?.to_str())
        .any(|v| v.starts_with(|c: char| c.is_ascii_digit()) && !super::newer(&release.tag, v))
}

/// The value of `key` in `bundle`'s `Info.plist`.
fn plist_value(bundle: &Path, key: &str) -> Option<String> {
    let out = run(Command::new("/usr/bin/plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(bundle.join("Contents/Info.plist")))
    .ok()?;
    Some(out.trim().to_string())
}

/// Whether the app at `bundle` is newer than the one running.
fn upgraded(bundle: &Path) -> bool {
    plist_value(bundle, "CFBundleShortVersionString").is_some_and(|v| super::newer(&v, super::VERSION))
}

/// The key in the bundle's `Info.plist` with the session protocol its app speaks, which `cargo
/// xtask bundle` writes.
const PROTOCOL_KEY: &str = "LenaSessionProtocol";

/// The session protocol the installed app at `bundle` speaks; `None` when it does not say.
pub fn session_protocol(bundle: &Path) -> Option<u32> {
    plist_value(bundle, PROTOCOL_KEY)?.parse().ok()
}

/// The `.app` bundle that holds `exe`.
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .map(Path::to_path_buf)
}

/// What an install is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Step {
    #[default]
    Downloading,
    Verifying,
    Unpacking,
    Signing,
    Replacing,
    Brew,
}

impl Step {
    pub fn label(self) -> &'static str {
        match self {
            Step::Downloading => crate::t!("update.step.downloading"),
            Step::Verifying => crate::t!("update.step.verifying"),
            Step::Unpacking => crate::t!("update.step.unpacking"),
            Step::Signing => crate::t!("update.step.signing"),
            Step::Replacing => crate::t!("update.step.replacing"),
            Step::Brew => crate::t!("update.step.brew"),
        }
    }
}

/// Why an install failed. The running app keeps running in every case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The app does not run from a bundle, so there is nothing to replace.
    NotBundle,
    /// The release lacks this asset.
    Missing(String),
    /// A download failed, with `curl`'s complaint.
    Download(String),
    /// The zip does not match its checksum.
    Checksum,
    /// The zip did not unpack to a `Lena.app`.
    Unpack,
    /// This folder cannot be written to.
    Permission(PathBuf),
    /// The bundle could not be swapped; the old one is back.
    Replace(String),
    /// Homebrew refuses the tap until it is trusted.
    Untrusted,
    /// Homebrew has no newer version yet.
    Behind,
    /// `brew` failed, with the end of its output.
    Brew(String),
    /// There is no app any more where this one was started from.
    Gone(PathBuf),
}

impl Error {
    pub fn message(&self) -> String {
        match self {
            Error::NotBundle => crate::t!("update.error.not-bundle").into(),
            Error::Missing(name) => crate::t!("update.error.missing", name = name),
            Error::Download(why) => crate::t!("update.error.download", why = why),
            Error::Checksum => crate::t!("update.error.checksum").into(),
            Error::Unpack => crate::t!("update.error.unpack").into(),
            Error::Permission(dir) => crate::t!("update.error.permission", dir = dir.display()),
            Error::Replace(why) => crate::t!("update.error.replace", why = why),
            Error::Untrusted => crate::t!("update.error.untrusted").into(),
            Error::Behind => crate::t!("update.error.behind").into(),
            Error::Brew(tail) => crate::t!("update.error.brew", tail = tail),
            Error::Gone(path) => crate::t!("update.error.gone", path = path.display()),
        }
    }

    /// The command that gets past it, when one does.
    pub fn command(&self) -> Option<&'static str> {
        match self {
            Error::Untrusted => Some(TRUST),
            Error::Permission(_) | Error::NotBundle | Error::Gone(_) => Some(super::SCRIPT_UPGRADE),
            Error::Behind | Error::Brew(_) => Some(super::BREW_UPGRADE),
            _ => None,
        }
    }
}

/// The tap the cask lives in.
const TAP: &str = "sthbryan/tap";

/// What newer Homebrew asks before it installs from a third-party tap.
pub const TRUST: &str = "brew trust sthbryan/tap";

/// What the install thread reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Step(Step),
    /// A line of `brew`'s output.
    Log(String),
    Done(Result<(), Error>),
}

/// An install running on its own thread.
pub struct Install {
    rx: Receiver<Event>,
}

impl Install {
    /// Installs `release` by `method`; `wake` is called after each event.
    pub fn start(release: Release, method: Method, wake: Option<Waker>) -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let report = Reporter { tx, wake };
            let result = match method {
                Method::Brew { prefix, bundle } => match brew_upgrade(&prefix, &bundle, &report) {
                    // The app was put back to an older one behind Homebrew's back: it would say
                    // "already installed" for ever, so the release goes in without it.
                    Err(Error::Behind) if cask_records(&prefix, &release) => {
                        replace_from_release(&release, &bundle, &report)
                    }
                    result => result,
                },
                Method::Bundle(bundle) => replace_from_release(&release, &bundle, &report),
            };
            report.send(Event::Done(result));
        });
        Install { rx }
    }

    /// An install that ended with `result`.
    #[cfg(test)]
    pub fn ended(result: Result<(), Error>) -> Self {
        let (tx, rx) = channel();
        let _ = tx.send(Event::Done(result));
        Install { rx }
    }

    /// The events since the last call.
    pub fn events(&self) -> Vec<Event> {
        self.rx.try_iter().collect()
    }
}

struct Reporter {
    tx: Sender<Event>,
    wake: Option<Waker>,
}

impl Reporter {
    fn send(&self, event: Event) {
        let _ = self.tx.send(event);
        if let Some(wake) = &self.wake {
            wake();
        }
    }
}

/// Upgrades `bundle` with `brew upgrade --cask lena` of the Homebrew at `prefix`, passing its
/// output on line by line.
fn brew_upgrade(prefix: &Path, bundle: &Path, report: &Reporter) -> Result<(), Error> {
    report.send(Event::Step(Step::Brew));
    let dir = prefix.join("bin");
    let path = format!(
        "{}:/usr/bin:/bin:/usr/sbin:/sbin:{}",
        dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut child = Command::new(dir.join("brew"))
        .args(["upgrade", "--cask", "lena"])
        .env("PATH", path)
        .env("HOMEBREW_NO_ENV_HINTS", "1")
        .env("NONINTERACTIVE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Error::Brew(e.to_string()))?;
    let (lines_tx, lines_rx) = channel::<String>();
    let readers: Vec<_> = [
        child.stdout.take().map(|o| Box::new(o) as Box<dyn Read + Send>),
        child.stderr.take().map(|e| Box::new(e) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    .map(|stream| {
        let lines_tx = lines_tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                let _ = lines_tx.send(line);
            }
        })
    })
    .collect();
    drop(lines_tx);
    let mut log = String::new();
    for line in lines_rx {
        log.push_str(&line);
        log.push('\n');
        report.send(Event::Log(line));
    }
    for r in readers {
        let _ = r.join();
    }
    let ok = child.wait().is_ok_and(|s| s.success());
    if ok && !bundle.exists() {
        return Err(Error::Gone(bundle.to_path_buf()));
    }
    brew_outcome(ok, upgraded(bundle), &log)
}

/// What `brew upgrade` did: `ok` when it succeeded, `upgraded` when the app on disk is now newer
/// than the running one. What it printed only explains a failure.
pub fn brew_outcome(ok: bool, upgraded: bool, log: &str) -> Result<(), Error> {
    if ok {
        return if upgraded { Ok(()) } else { Err(Error::Behind) };
    }
    let refused = log
        .lines()
        .map(str::to_lowercase)
        .any(|l| l.contains(TAP) && ["untrusted", "not trusted", "brew trust"].iter().any(|w| l.contains(w)));
    Err(if refused {
        Error::Untrusted
    } else {
        Error::Brew(tail(log, 3))
    })
}

/// The last `n` non-empty lines of `log`.
pub fn tail(log: &str, n: usize) -> String {
    let lines: Vec<&str> = log.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// The CPU, as release zips name it.
fn arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    }
}

/// Downloads, checks, unpacks and signs `release`'s app, then swaps it for `bundle`.
fn replace_from_release(release: &Release, bundle: &Path, report: &Reporter) -> Result<(), Error> {
    let parent = bundle.parent().ok_or(Error::NotBundle)?;
    writable(parent)?;
    let (zip, sums) = release.download(arch()).map_err(Error::Missing)?;
    let tmp = Temp::new()?;
    report.send(Event::Step(Step::Downloading));
    let sums_path = tmp.0.join(release::CHECKSUMS);
    let zip_path = tmp.0.join(&zip.name);
    fetch(&sums.url, &sums_path)?;
    fetch(&zip.url, &zip_path)?;
    report.send(Event::Step(Step::Verifying));
    let listed = std::fs::read_to_string(&sums_path).map_err(|e| Error::Download(e.to_string()))?;
    let want = release::checksum(&listed, &zip.name)
        .ok_or_else(|| Error::Missing(format!("{} ({})", release::CHECKSUMS, zip.name)))?;
    if sha256(&zip_path)? != want {
        return Err(Error::Checksum);
    }
    report.send(Event::Step(Step::Unpacking));
    let out = tmp.0.join("x");
    run(Command::new("/usr/bin/ditto")
        .arg("-x")
        .arg("-k")
        .arg(&zip_path)
        .arg(&out))
    .map_err(|_| Error::Unpack)?;
    let app = out.join("Lena.app");
    if !app.join("Contents/MacOS/lena").is_file() {
        return Err(Error::Unpack);
    }
    report.send(Event::Step(Step::Signing));
    sign(&app);
    report.send(Event::Step(Step::Replacing));
    replace(bundle, &app)
}

/// Fails with [`Error::Permission`] when no file can be made in `dir`.
fn writable(dir: &Path) -> Result<(), Error> {
    let probe = dir.join(format!(".lena-update-{}", std::process::id()));
    match std::fs::File::create(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            Ok(())
        }
        Err(_) => Err(Error::Permission(dir.to_path_buf())),
    }
}

/// A temporary folder, removed when dropped.
struct Temp(PathBuf);

impl Temp {
    fn new() -> Result<Temp, Error> {
        let dir = std::env::temp_dir().join(format!("lena-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| Error::Download(e.to_string()))?;
        Ok(Temp(dir))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs `cmd`; `Err` with its complaint when it cannot start or fails.
fn run(cmd: &mut Command) -> Result<String, String> {
    let out = cmd.stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(tail(&String::from_utf8_lossy(&out.stderr), 1))
    }
}

/// Downloads `url` to `to` over HTTPS only.
fn fetch(url: &str, to: &Path) -> Result<(), Error> {
    run(Command::new("curl")
        .args(["-fsSL", "--proto", "=https", "--proto-redir", "=https"])
        .args(["--connect-timeout", "10", "--max-time", "600", "-o"])
        .arg(to)
        .arg(url))
    .map(drop)
    .map_err(Error::Download)
}

/// The sha256 of the file at `path`, in lower case.
fn sha256(path: &Path) -> Result<String, Error> {
    let out = run(Command::new("/usr/bin/shasum").args(["-a", "256"]).arg(path)).map_err(|_| Error::Checksum)?;
    out.split_whitespace()
        .next()
        .map(str::to_ascii_lowercase)
        .ok_or(Error::Checksum)
}

/// Signs `app` ad hoc and clears its extended attributes, as the cask and `install.sh` do: Lena
/// is not notarized. Failures are left to macOS to report when it opens the app.
fn sign(app: &Path) {
    let _ = run(Command::new("/usr/bin/codesign")
        .args(["--force", "--deep", "--sign", "-"])
        .arg(app));
    let _ = run(Command::new("/usr/bin/xattr").arg("-cr").arg(app));
}

/// Puts the bundle `new` where `current` is: `new` moves beside it first (copied when it is on
/// another volume), `current` moves aside, `new` moves in, and the old one is removed; when
/// `new` cannot move in, `current` moves back.
pub fn replace(current: &Path, new: &Path) -> Result<(), Error> {
    let parent = current.parent().ok_or(Error::NotBundle)?;
    let name = current
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let pid = std::process::id();
    let staged = parent.join(format!(".{name}.new-{pid}"));
    let aside = parent.join(format!(".{name}.old-{pid}"));
    for stale in [&staged, &aside] {
        let _ = std::fs::remove_dir_all(stale);
    }
    if std::fs::rename(new, &staged).is_err() {
        run(Command::new("/usr/bin/ditto").arg(new).arg(&staged)).map_err(|e| {
            let _ = std::fs::remove_dir_all(&staged);
            permission_or(parent, Error::Replace(e))
        })?;
    }
    let result = swap(current, &staged, &aside, |from, to| std::fs::rename(from, to));
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staged);
    }
    result.map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => Error::Permission(parent.to_path_buf()),
        _ => Error::Replace(e.to_string()),
    })
}

fn permission_or(dir: &Path, e: Error) -> Error {
    match e {
        Error::Replace(why) if why.contains("Permission denied") => Error::Permission(dir.to_path_buf()),
        e => e,
    }
}

/// Moves `current` to `aside` and `staged` to `current` with `mv`, then removes `aside`; when the
/// second move fails, `aside` moves back to `current`.
pub fn swap(
    current: &Path,
    staged: &Path,
    aside: &Path,
    mv: impl Fn(&Path, &Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    mv(current, aside)?;
    if let Err(e) = mv(staged, current) {
        mv(aside, current)?;
        return Err(e);
    }
    let _ = std::fs::remove_dir_all(aside);
    Ok(())
}

#[cfg(test)]
mod tests;
