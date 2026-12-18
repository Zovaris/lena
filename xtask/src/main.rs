//! Repository tasks. `cargo xtask snapshot [--update]` renders every scene headless and
//! compares it with the reference PNG in `snapshots/`. `cargo xtask compare [app...]`
//! renders the app's scene for each reference screenshot in `references/` and reports how
//! far it is from the reference terminal. `cargo xtask snapshot --apps` records the
//! full-screen apps (vim, btop, lazygit, Zellij) into `snapshots/apps/`; they need those tools
//! installed and their output changes from run to run, so they are recorded, not compared.
//! `cargo xtask bench` prints frame cost for a screen of dense emoji and CJK.
//! `cargo xtask bundle` builds the macOS app into `target/release/`, and `cargo xtask install`
//! also copies it to `~/Applications`; see `docs/packaging.md`. `cargo xtask release` builds the
//! release zip, checksums and cask into `target/dist/` (`--publish` also creates the GitHub
//! release), and `cargo xtask cask <sha256>` renders the Homebrew cask.

mod bench;
mod bundle;
mod compare;
mod release;
mod scenes;
mod snapshot;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use bench::bench;
use compare::compare_references;
use snapshot::{apps, snapshot};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("snapshot") if args.iter().any(|a| a == "--apps") => apps(),
        Some("snapshot") => snapshot(args.iter().any(|a| a == "--update")),
        Some("compare") => compare_references(&args[1..]),
        Some("bench") => bench(),
        Some("bundle") => bundle::report(
            "bundle",
            bundle::bundle(&root(), args.iter().any(|a| a == "--universal")),
        ),
        Some("release") => release::release(&root(), &args[1..]),
        Some("cask") => release::cask(&root(), &args[1..]),
        Some("install") => bundle::report("install", bundle::install(&root())),
        _ => {
            eprintln!(
                "usage: cargo xtask snapshot [--update | --apps]\n       cargo xtask compare [app...] [--image <png>]\n       cargo xtask bench\n       cargo xtask bundle [--universal] | install\n       cargo xtask release [--arm64] [--publish]\n       cargo xtask cask <sha256> [version] [--write]"
            );
            ExitCode::FAILURE
        }
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}
