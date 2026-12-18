//! `cargo xtask bench`: frame cost for a screen of dense emoji and CJK.

use std::process::{Command, ExitCode};

use crate::root;

/// Measures frame cost for a screen of dense emoji and CJK in a release build; see
/// `app/src/bench.rs`.
pub(crate) fn bench() -> ExitCode {
    let status = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .current_dir(root())
        .args(["run", "--release", "--quiet", "--", "--bench"])
        .status()
        .expect("run cargo");
    if status.success() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
