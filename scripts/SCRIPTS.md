# Scripts

One line per script: name — what — when.

- `cargo xtask snapshot` — renders every checked scene headless (settled frames in virtual time, replaying `xtask/scenes/<scene>.json` and waiting for the PTY to go quiet before each frame) with the macOS window buttons drawn over it, fails when visible content comes within 4 pt of them, and compares it with the reference PNG in `$LENA_SNAPSHOTS` or `../terminal-lab/snapshots/` (the images live in the private terminal-lab repo; without them it only renders into `snapshots/out/`, tolerance: 8 per channel, 0.1% of pixels) — before a UI change lands; local only: on GitHub's macOS runners (paravirtual Metal) Rune panics uploading glyphs (`copy_buffer_to_texture: cannot access a mapped or pending-map buffer`), so CI runs format, lint and tests only.
- `cargo xtask snapshot --update` — rewrites the reference PNGs from the current render — when a UI change is intended.
- `cargo xtask snapshot --apps` — records vim, btop, lazygit and Zellij at 100×30 into `snapshots/out/apps/`, replaying `xtask/scenes/apps/<scene>.json`; needs those tools installed and is not compared — after a change to the terminal or its input.
- `scripts/icon/build.sh` — renders `packaging/icon.svg` at every macOS icon size with headless Brave or Chrome (`BROWSER` overrides), packs `packaging/AppIcon.icns` with `iconutil` and writes `docs/icon.png`; needs a Chromium browser — after changing the icon SVG.
