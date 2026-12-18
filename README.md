<h1 align="center">Lena</h1>

<p align="center">
  <img src="./packaging/icon.svg" alt="Lena" width="112" height="112" />
</p>

<p align="center">
  <strong>A macOS terminal that knows what your projects are doing.</strong><br />
  Tabs grouped by repository, splits, git and system at a glance, drawn on the GPU at 120 Hz.
</p>

<p align="center">
  <img src="./snapshots/full.png" alt="Lena: tabs grouped by project in the sidebar, a shell in the middle, git, Docker and system readings on the right" width="860" />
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

## Status

Experimental. The config, the keys and the file formats can still change between versions.
macOS only for now (13 or later); the code keeps Linux in mind, but nothing is built or tested
there yet.

## Build and run

Needs a Mac and Rust (the toolchain is pinned in `rust-toolchain.toml`; `rustup` picks it up).

```bash
git clone https://github.com/Zovaris/lena.git
cd lena
cargo run --release
```

To get an app for the Dock and the Finder:

```bash
cargo xtask bundle    # builds and ad-hoc signs target/release/Lena.app
cargo xtask install   # the same, copied to ~/Applications
```

More in [docs/packaging.md](docs/packaging.md).

## Configure

Settings live in `~/.config/lena/config`, one `key = value` per line. The settings window
(⌘,) writes most of them for you; the full list is at the top of
[`app/src/config/settings/mod.rs`](app/src/config/settings/mod.rs).

```
theme = rose-pine
font-size = 14
layout = minimal
keybind = cmd+e = split_right
```

## License

MIT or Apache-2.0, at your option.
