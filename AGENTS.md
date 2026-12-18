# AGENTS.md

- Build: `cargo build` (package and binary `lena`)
- Run: `cargo run` (`cargo run --release` for real use)
- Test: `cargo test --workspace`
- Lint: `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- Snapshots: `cargo xtask snapshot` renders each scene headless into `snapshots/out/` and compares it with `snapshots/<scene>.png`; `cargo xtask snapshot --update` rewrites the references; `cargo xtask snapshot --apps` records vim, btop, lazygit and Zellij into `snapshots/apps/`.
- Scenes and fixtures: the snapshot scenes (`app/src/scenes/`) and the fixed data they draw (`sample()`, `fixture()`, `set_activity`, ...) are gated with `#[cfg(any(test, feature = "tooling"))]`, so the release build ships none of them. `cargo xtask snapshot` runs the app with `--features tooling`, which compiles them in; gate any new scene-only helper the same way.
- Tests: a test module over ~150 lines lives in a sibling `tests.rs` (`#[cfg(test)] mod tests;`); the window-level tests that drive `State` through the scenes live in `app/src/tests/`.
- Settings: `~/.config/lena/config`, one `key = value` per line; see `app/src/config/settings/mod.rs`.
- Reference comparison: `scripts/reference/capture.sh` captures WezTerm screenshots into `references/`; `cargo xtask compare` reports how far the app is from them.
- Benchmark: `cargo xtask bench` prints p50/p99 frame cost for a 200×60 screen of dense emoji and CJK against the 120 Hz budget (8.33 ms).
- App bundle: `cargo xtask bundle` builds and ad-hoc signs `target/release/Lena.app`; `cargo xtask install` also copies it to `~/Applications`. See [docs/packaging.md](docs/packaging.md).
