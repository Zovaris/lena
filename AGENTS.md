# AGENTS.md

- Build: `cargo build` (package and binary `lena`)
- Run: `cargo run` (`cargo run --release` for real use)
- Test: `cargo test --workspace`
- Lint: `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- Snapshots: `cargo xtask snapshot` renders each scene headless into `snapshots/out/` and compares it with `<refs>/<scene>.png`, where `<refs>` is `$LENA_SNAPSHOTS` or `../terminal-lab/snapshots/` (the reference images are not in this repo; with neither present it only renders and says so). `cargo xtask snapshot --update` rewrites the references there; `cargo xtask snapshot --apps` records vim, btop, lazygit and Zellij into `snapshots/out/apps/`. Scene inputs (replayed keys, the vim fixture) live in `xtask/scenes/`.
- Scenes and fixtures: the snapshot scenes (`app/src/scenes/`) and the fixed data they draw (`sample()`, `fixture()`, `set_activity`, ...) are gated with `#[cfg(any(test, feature = "tooling"))]`, so the release build ships none of them. `cargo xtask snapshot` runs the app with `--features tooling`, which compiles them in; gate any new scene-only helper the same way.
- Tests: a test module over ~150 lines lives in a sibling `tests.rs` (`#[cfg(test)] mod tests;`); the window-level tests that drive `State` through the scenes live in `app/src/tests/`.
- UI text: every string the chrome shows goes through `t!("key")` / `t!("key", name = value)` / `tn!("key", count)` (`app/src/i18n/`), with its English in `app/locales/app/en.json` and the other languages beside it; a key missing from `en.json` fails the build, and `cargo test i18n` checks that every locale has every key with the same `{{placeholders}}` and that no literal UI text slips into the chrome. Terminal content, commands, chords, config keys and product names stay untranslated. Adding a language: see [docs/i18n.md](docs/i18n.md).
- Settings: `~/.config/lena/config`, one `key = value` per line; see `app/src/config/settings/mod.rs`.
- Benchmark: `cargo xtask bench` prints p50/p99 frame cost for a 200×60 screen of dense emoji and CJK, and for scrolling a long git diff, against the 120 Hz budget (8.33 ms).
- App bundle: `cargo xtask bundle` builds and ad-hoc signs `target/release/Lena.app`; `cargo xtask install` also copies it to `~/Applications`. See [docs/packaging.md](docs/packaging.md).
- Release: `cargo xtask release [--publish]` builds the universal zip, `checksums.txt` and the Homebrew cask (`lena.rb`, its template embedded in `xtask/src/release.rs`) into `target/dist/`; the tag workflow is `.github/workflows/release.yml`.

## Code map

`app/src/` (the `lena` binary); config, input and service modules keep their old crate-root paths through re-exports in `main.rs`.
- `main.rs`: entry point, module list and the crate-root re-exports.
- `app/`: the window's `State`, action dispatch (`perform`), input routing, polling, the root view and the tab-group commands.
- `intent.rs`: what the chrome and pickers ask the app for.
- `i18n/`: the compiled-in message catalogs (`app/locales/`), the `t!`/`tn!` macros and the `language` setting.
- `config/`: `settings/` (the config file), `theme`, `actions/` (the `ACTIONS` table, chords, categories) and `keymap` (`keybind` lines).
- `input/`: key encoding, selection, quick select, copy mode, find, links and fuzzy matching.
- `blocks/`: OSC 133 command blocks and the `gutter` that draws their marks.
- `term/` (`vt` is its old path): the terminal thread, screen, PTY and key encoding.
- `tab.rs` and `panes/`: a tab's split-pane tree, its layout and the panes.
- `groups/`: the tab-group model.
- `picker/`: the fuzzy pickers (projects, palette, hosts, passwords, sessions, groups).
- `chrome/`: the window chrome: `shell/` (caption, sidebar, tab bar, status bar, context menu, toasts), `overlay/` (help, settings and its appearance page, hosts, passwords) and `kit/` (shared text styles, icons, controls, form pieces).
- `gitview/`, `docker/`, `sysmon/`: the native panels.
- `hosts/`, `passwords/`: SSH hosts and Keychain-backed passwords.
- `mux/`: the session server that keeps shells alive between windows.
- `services/`: background services (activity, bundle, notify, pr, probe, process, shell, sound, update).
- `paths.rs`: home folder and `~` helpers.
- `bench.rs`: the headless frame-time benchmark.
- `scenes/` and `tests/`: snapshot scenes (tooling only) and window-level tests.

`xtask/src/`: `snapshot`, `bench`, `bundle`, `release` (zip, checksums, cask) and the `scenes` list the snapshots render.
