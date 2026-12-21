//! `cargo xtask bench`: frame cost for a screen of dense emoji and CJK, and for a long diff.

use std::process::{Command, ExitCode};

use crate::root;

/// Measures frame cost for a screen of dense emoji and CJK, and for scrolling a diff of
/// several thousand lines, in a release build; see `app/src/bench.rs`.
pub(crate) fn bench() -> ExitCode {
    let status = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .current_dir(root())
        .args(["run", "--release", "--quiet", "--features", "tooling", "--", "--bench"])
        .status()
        .expect("run cargo");
    if status.success() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
