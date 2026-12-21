<h1 align="center">Lena</h1>

<p align="center">
  <img src="./docs/icon.png" alt="Lena" width="128" height="128" />
</p>

<p align="center">
  <strong>A macOS terminal that knows what your projects are doing.</strong><br />
  Tabs grouped by repository, splits, git and system at a glance, drawn on the GPU at 120 Hz.
</p>

<p align="center">
  <img src="./docs/images/lena.png" alt="Lena: tabs grouped by project in the sidebar, a shell in the middle, git, Docker and system readings on the right" width="860" />
</p>

---

Lena is a terminal emulator written in Rust. The screen is [libghostty-vt](https://github.com/ghostty-org/ghostty)
on its own thread; the window is drawn with Rune, a GPU UI toolkit on Metal. Around the
grid it keeps a little context: which project and branch each tab is in, what is running, whether
a command failed. Everything else stays out of the way, down to a window with only the terminal.

## What it does

- **Tabs grouped by project**, in a sidebar or along the top, with the branch, the running
  program and an activity dot for each.
- **Splits, a drawer and zoom**, with the keys iTerm2 and Ghostty users already know.
- **Command blocks**: jump between prompts and failed commands, copy a command's output, run it
  again. Comes with zsh integration.
- **Quick select and copy mode** for URLs, hashes, paths and addresses on the screen.
- **Git view, Docker and system panels**, the pull request of the branch in the status bar.
- **SSH hosts and saved passwords**, the passwords kept in the macOS Keychain.
- **Sessions that outlive the window** (optional): quit, reopen, and the shells are still there.
- **Keybindings you can change** in a plain config file. See [docs/keybindings.md](docs/keybindings.md).

## Install

macOS 13 or later, on Apple silicon or Intel (one universal app).

```bash
brew tap sthbryan/tap
brew install --cask lena
```

Newer Homebrew versions refuse casks from a tap you have not trusted yet. If `brew install` (or
an upgrade) stops with a message about an untrusted tap, trust it once and run the command again:

```bash
brew trust sthbryan/tap
```

Without Homebrew, the installer downloads the latest release, checks it against the release's
`checksums.txt` and puts `Lena.app` in `/Applications` (or `~/Applications`):

```bash
curl -fsSL https://raw.githubusercontent.com/Zovaris/lena/main/install.sh | sh
curl -fsSL https://raw.githubusercontent.com/Zovaris/lena/main/install.sh | sh -s 0.3.0   # a given version
```

Lena is signed ad hoc and not notarized yet. Both ways clear the quarantine attribute for you; if
macOS still refuses to open a copy you downloaded by hand, run:

```bash
xattr -dr com.apple.quarantine /Applications/Lena.app
codesign --force --deep --sign - /Applications/Lena.app
```

### Updates

**Lena ▸ Check for Updates…** in the menu bar, **Check for updates** in the palette (⌘⇧P) and the
button in Settings ▸ General ask GitHub for the latest release. When there is a newer one, the
General page shows its release notes and **Install and Restart**:

- The copy Homebrew installed runs `brew upgrade --cask lena` (from `/opt/homebrew/bin` or
  `/usr/local/bin`) and shows its output as it goes.
- Any other copy, even on a Mac that also has the cask, downloads the release zip, checks it against `checksums.txt`, signs it ad hoc,
  clears the quarantine attribute and swaps it for the running app; if the swap fails, the old
  app is put back. When Lena cannot write to the folder it lives in, it says so and gives the
  installer line instead.

Nothing installs without that click. Once the update is in place:

- When nothing would be lost, Lena restarts on its own: every tab is at its prompt, or
  `persist-sessions = on` keeps the shells running and the new version can bring them back.
- Otherwise it says what is running and asks. **Restart Anyway** ends it; **Later** leaves the old
  version running and folds the banner to one line with a **Restart** button, also in Settings ▸
  General. The button looks again first and asks before ending anything it had not named. If you
  quit Lena instead, the new version is the one that opens next.

`persist-sessions` is off by default, and without it a restart opens a fresh window: the shells end
and the tabs do not come back. Jobs left in a shell's background (`&`) are not detected.

Lena also checks once a day at launch, silently unless a newer release exists, in which case a
banner offers **Install and Restart**, **Release notes** and **Later**. Turn that off with
`update-check = off`; the manual check still works.

## First run

Open Lena from `/Applications`. It starts your login shell with its environment, in your home
folder, and adds a little zsh integration for prompt marks and command blocks
(`shell-integration = off` to skip it). A few keys to start with:

| Keys | Does |
| --- | --- |
| ⌘T / ⌘W | New tab / close the pane |
| ⌘D / ⌘⇧D | Split right / split down |
| ⌘O or ⌘P | Recent projects |
| ⌘⇧P | Every action, searchable |
| ⌘, | Settings |
| ⌘/ | Shortcuts and help |

## Configure

Settings live in `~/.config/lena/config`, one `key = value` per line. The settings window
(⌘,) writes most of them for you; the full list is at the top of
[`app/src/config/settings/mod.rs`](app/src/config/settings/mod.rs).

```
theme = rose-pine            # graphite, graphite-light, rose-pine or ayu
font-family = JetBrains Mono  # any installed monospaced font
font-size = 14
layout = minimal             # terminal-only, minimal, balanced or full
keybind = cmd+e = split_right
keybind = cmd+k = none
```

`keybind = <chord> = <action>` binds a key and `= none` frees one; the action names and chord
syntax are in [docs/keybindings.md](docs/keybindings.md).

## Optional tools

Lena works on its own; these make parts of it light up, and each part hides or says what is
missing when its tool is not there.

| Tool | Gives you |
| --- | --- |
| `git` | Branch, changes and the git view |
| [`gh`](https://cli.github.com) | The branch's pull request and checks, pull request lists |
| Docker, OrbStack or Kiri | The Docker panel and the running-containers count |
| Tailscale | Tailnet hosts and your Tailscale IP |

## Status

Early. The config, the keys and the file formats can still change between versions. macOS only
for now; the code keeps Linux in mind, but nothing is built or tested there yet.

## Build from source

Needs a Mac and Rust (the toolchain is pinned in `rust-toolchain.toml`; `rustup` picks it up).

```bash
git clone https://github.com/Zovaris/lena.git
cd lena
cargo run --release
cargo xtask bundle    # target/release/Lena.app, signed ad hoc
cargo xtask install   # the same, copied to ~/Applications
```

More in [docs/packaging.md](docs/packaging.md).

## Contributing

Issues and pull requests are welcome. Before opening one, run what CI runs:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo xtask snapshot   # renders every scene and compares it with $LENA_SNAPSHOTS or ../terminal-lab/snapshots/
```

The snapshot reference images are kept in a separate private repository; without them `cargo xtask snapshot` still renders every scene into `snapshots/out/` and skips the comparison.

[AGENTS.md](AGENTS.md) has the code map. Commits follow
[Conventional Commits](https://www.conventionalcommits.org).

## License

[MIT](LICENSE).
