//! Running from a `.app` bundle (see `docs/packaging.md`): its resources, and the login shell's
//! environment, which an app opened from the Finder does not inherit.
//!
//! Outside a bundle (`cargo run`, the tests) every resource falls back to the copy compiled in
//! from the source tree, and the environment is left as it is.

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::startup;

/// Set on the relaunched process once the login environment is in place.
const LOADED: &str = "LENA_LOGIN_ENV";

/// Printed before `env -0`, so what the user's startup files print is skipped.
const MARKER: &str = "__LENA_ENV__";

/// How long the login shell may take to report its environment.
const TIMEOUT: Duration = Duration::from_secs(5);

/// Variables that describe the probing shell rather than the user's environment.
const SKIP: &[&str] = &["_", "PWD", "OLDPWD", "SHLVL", LOADED];

/// The fonts the app registers, in this order, under `Contents/Resources/fonts`.
pub const FONT_FILES: &[&str] = &[
    "JetBrainsMono-Regular.ttf",
    "JetBrainsMono-Bold.ttf",
    "JetBrainsMono-Italic.ttf",
    "JetBrainsMono-BoldItalic.ttf",
    "SymbolsNerdFontMono-Regular.ttf",
];

/// `Contents/Resources` of the bundle the executable runs from, if it runs from one.
pub fn resources() -> Option<PathBuf> {
    resources_of(&std::env::current_exe().ok()?)
}

/// `Contents/Resources` for an executable at `<name>.app/Contents/MacOS/<exe>`.
fn resources_of(exe: &Path) -> Option<PathBuf> {
    let contents = exe.parent()?.parent()?;
    let app = contents.parent()?;
    let bundled = contents.file_name()? == "Contents" && app.extension()? == "app";
    bundled.then(|| contents.join("Resources")).filter(|r| r.is_dir())
}

/// The fonts from the bundle, or `embedded` when not in one or a file is missing.
pub fn fonts(embedded: &'static [&'static [u8]]) -> &'static [&'static [u8]] {
    let Some(dir) = resources().map(|r| r.join("fonts")) else {
        return embedded;
    };
    let read: Option<Vec<&'static [u8]>> = FONT_FILES
        .iter()
        .map(|f| std::fs::read(dir.join(f)).ok().map(|b| &*Vec::leak(b)))
        .collect();
    match read {
        Some(fonts) => Vec::leak(fonts),
        None => {
            eprintln!(
                "terminal: fonts missing from {}, using the built-in ones",
                dir.display()
            );
            embedded
        }
    }
}

/// Relaunches the app with the login shell's environment when it was opened from the Finder
/// (or the Dock, or `open`): launchd gives such apps a bare `PATH`, without Homebrew, cargo and
/// the rest. Returns when there is nothing to do or the shell cannot be asked.
pub fn adopt_login_env() {
    if resources().is_none() || std::env::var_os(LOADED).is_some() || std::env::var_os("TERM").is_some() {
        return;
    }
    let asked = Instant::now();
    let Some(env) = login_env() else {
        return;
    };
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut relaunch = Command::new(exe);
    relaunch
        .args(std::env::args_os().skip(1))
        .env_clear()
        .envs(env)
        .env(LOADED, "1");
    if let Some(log) = std::env::var_os(startup::VAR).filter(|_| startup::enabled()) {
        let ms = asked.elapsed().as_millis().to_string();
        relaunch.env(startup::VAR, log).env(startup::LOGIN_VAR, ms);
    }
    let err = relaunch.exec();
    eprintln!("lena: cannot relaunch with the login environment: {err}");
}

/// The environment of an interactive login shell, so both `.zprofile` and `.zshrc` (or their
/// bash equivalents) have run; `None` if it fails or takes longer than [`TIMEOUT`].
fn login_env() -> Option<Vec<(String, String)>> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let mut child = Command::new(&shell)
        .args(["-l", "-i", "-c", &format!("printf '%s' {MARKER}; command env -0")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        std::io::Read::read_to_end(&mut stdout, &mut out).ok().map(|_| out)
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(None) if start.elapsed() < TIMEOUT => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                eprintln!("lena: {shell} did not report its environment");
                return None;
            }
        }
    }
    parse_env(&reader.join().ok()??)
}

/// The variables after [`MARKER`] in `env -0` output, without those in [`SKIP`]; `None` when
/// the marker is missing or there is no `PATH`.
fn parse_env(out: &[u8]) -> Option<Vec<(String, String)>> {
    let out = String::from_utf8_lossy(out);
    let (_, env) = out.rsplit_once(MARKER)?;
    let vars: Vec<(String, String)> = env
        .split('\0')
        .filter_map(|entry| entry.split_once('='))
        .filter(|(k, _)| !k.is_empty() && !SKIP.contains(k))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    vars.iter().any(|(k, _)| k == "PATH").then_some(vars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resources_are_found_only_inside_an_app_bundle() {
        let root = std::env::temp_dir().join(format!("terminal-bundle-{}", std::process::id()));
        let app = root.join("Lena.app/Contents");
        std::fs::create_dir_all(app.join("MacOS")).unwrap();
        std::fs::create_dir_all(app.join("Resources")).unwrap();
        std::fs::create_dir_all(root.join("target/release")).unwrap();
        let found = resources_of(&app.join("MacOS/lena"));
        let bare = resources_of(&root.join("target/release/lena"));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(found, Some(app.join("Resources")));
        assert_eq!(bare, None);
    }

    #[test]
    fn the_environment_skips_startup_noise_and_the_probing_shell() {
        let out = format!("Welcome!\n{MARKER}PATH=/opt/homebrew/bin:/usr/bin\0SHLVL=2\0A=b=c\0_=/usr/bin/env\0");
        let env = parse_env(out.as_bytes()).unwrap();
        assert_eq!(
            env,
            [
                ("PATH".to_string(), "/opt/homebrew/bin:/usr/bin".to_string()),
                ("A".to_string(), "b=c".to_string())
            ]
        );
        assert_eq!(parse_env(b"PATH=/usr/bin\0"), None);
        assert_eq!(parse_env(format!("{MARKER}HOME=/x\0").as_bytes()), None);
    }

    #[test]
    fn the_login_shell_reports_a_path() {
        if !Path::new("/bin/zsh").exists() {
            return;
        }
        let env = login_env().expect("login environment");
        assert!(env.iter().any(|(k, v)| k == "PATH" && v.contains("/usr/bin")));
    }

    #[test]
    fn the_bundled_font_list_matches_the_embedded_one() {
        assert_eq!(FONT_FILES.len(), crate::FONTS.len());
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts");
        for (file, embedded) in FONT_FILES.iter().zip(crate::FONTS) {
            assert_eq!(std::fs::read(dir.join(file)).unwrap(), *embedded, "{file}");
        }
    }
}
