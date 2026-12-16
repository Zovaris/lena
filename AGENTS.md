# AGENTS.md

- Build: `cargo build`
- Run: `cargo run`
- Test: `cargo test --workspace`
- Lint: `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- Snapshots: `cargo xtask snapshot` renders each scene headless into `snapshots/out/` and compares it with `snapshots/<scene>.png`; `cargo xtask snapshot --update` rewrites the references; `cargo xtask snapshot --apps` records vim, btop, lazygit and Zellij into `snapshots/apps/`.
- Reference comparison: `scripts/reference/capture.sh` captures WezTerm screenshots into `references/`; `cargo xtask compare` reports how far the app is from them.
