//! An opt-in launch timing log: `LENA_STARTUP_LOG=<file>` (or `=1` for stderr) writes, once the
//! shell's first output has been drawn, when the process reached each step on the way there,
//! in milliseconds from its start.
//!
//! The steps are Rune's launch marks (event loop, fonts, `setup`, window, GPU, first frame; see
//! `rune::marks`) and Lena's own:
//!
//! - `lena.main`: `main` entered (after a relaunch with the login environment, if any).
//! - `lena.first_frame`: the first frame was drawn.
//! - `lena.output`: a pane's shell printed for the first time.
//! - `lena.prompt`: the first frame drawn after that output, so the prompt is on screen.
//!
//! When the app relaunched itself with the login shell's environment, the time that took comes
//! first as `login_env`; the marks count from the relaunched process's start.
//!
//! Without the variable every call here is one relaxed atomic load.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The variable that turns the log on: a file to append to, or `1` for stderr.
pub const VAR: &str = "LENA_STARTUP_LOG";
/// How long the login shell took to report its environment, handed to the relaunched process.
pub const LOGIN_VAR: &str = "LENA_STARTUP_LOGIN_MS";

static ON: AtomicBool = AtomicBool::new(false);
static FRAME: AtomicBool = AtomicBool::new(false);
static OUTPUT: AtomicBool = AtomicBool::new(false);
static DONE: AtomicBool = AtomicBool::new(false);
/// `main`'s instant and the process's age then.
static ORIGIN: OnceLock<(Instant, Duration)> = OnceLock::new();
static WRITTEN: Mutex<()> = Mutex::new(());

/// Whether the log is on.
pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Starts the log when [`VAR`] is set; call first thing in `main`.
pub fn begin() {
    if std::env::var_os(VAR).is_none_or(|v| v.is_empty()) {
        return;
    }
    let age = rune::process_age().unwrap_or_default();
    let _ = ORIGIN.set((Instant::now(), age));
    ON.store(true, Ordering::Relaxed);
    rune::marks::mark("lena.main");
}

/// A pane's shell printed.
pub fn output() {
    if enabled() && !OUTPUT.swap(true, Ordering::Relaxed) {
        rune::marks::mark("lena.output");
    }
}

/// A frame was drawn: marks the first, and the prompt once output came before it, then writes
/// the log.
pub fn frame_drawn() {
    if !enabled() || DONE.load(Ordering::Relaxed) {
        return;
    }
    if !FRAME.swap(true, Ordering::Relaxed) {
        rune::marks::mark("lena.first_frame");
    }
    if OUTPUT.load(Ordering::Relaxed) && !DONE.swap(true, Ordering::Relaxed) {
        rune::marks::mark("lena.prompt");
        write(&report());
    }
}

/// The log's text: one `<ms> <step>` line per mark, in the order they were reached.
fn report() -> String {
    let Some(&(origin, age)) = ORIGIN.get() else {
        return String::new();
    };
    let mut out = String::new();
    if let Some(ms) = std::env::var(LOGIN_VAR).ok().and_then(|v| v.parse::<u64>().ok()) {
        out.push_str(&format!("{ms:>9.1} login_env\n"));
    }
    for (name, at) in rune::marks::marks() {
        out.push_str(&line(origin, age, at, name));
    }
    out
}

fn line(origin: Instant, age: Duration, at: Instant, name: &str) -> String {
    let since = match at.checked_duration_since(origin) {
        Some(after) => age + after,
        None => age.saturating_sub(origin - at),
    };
    format!("{:>9.1} {name}\n", since.as_secs_f64() * 1000.0)
}

fn write(text: &str) {
    let _guard = WRITTEN.lock();
    let target = std::env::var(VAR).unwrap_or_default();
    if target == "1" {
        eprint!("{text}");
        return;
    }
    let file = std::fs::OpenOptions::new().create(true).append(true).open(&target);
    match file {
        Ok(mut f) => {
            let _ = f.write_all(text.as_bytes());
        }
        Err(e) => eprintln!("lena: cannot write the startup log to {target}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_counts_from_the_process_start() {
        let origin = Instant::now();
        let age = Duration::from_millis(40);
        let after = origin + Duration::from_millis(10);
        assert_eq!(line(origin, age, after, "x"), "     50.0 x\n");
        let before = origin - Duration::from_millis(5);
        assert_eq!(line(origin, age, before, "y"), "     35.0 y\n");
    }
}
