# Scripts

One line per script: name — what — when.

- `cargo xtask snapshot` — renders every checked scene headless (settled frames in virtual time, replaying `snapshots/<scene>.json` and waiting for the PTY to go quiet before each frame) and compares it with the reference PNG in `snapshots/` (tolerance: 8 per channel, 0.1% of pixels) — before a UI change lands; local only: on GitHub's macOS runners (paravirtual Metal) Rune panics uploading glyphs (`copy_buffer_to_texture: cannot access a mapped or pending-map buffer`), so CI runs format, lint and tests only.
- `cargo xtask snapshot --update` — rewrites the reference PNGs from the current render — when a UI change is intended.
- `cargo xtask snapshot --apps` — records vim, btop, lazygit and Zellij at 100×30 into `snapshots/apps/`, replaying `snapshots/apps/<scene>.json`; needs those tools installed and is not compared — after a change to the terminal or its input.
- `scripts/reference/capture.sh [app...]` — opens vim, btop, lazygit and Zellij in WezTerm (your `~/.wezterm.lua`, 100×30, no title or tab bar, opaque, steady cursor) and saves each window as `references/<app>.png`; `COLS`, `ROWS` and `SETTLE` (seconds) override the defaults; needs WezTerm and the four apps installed and Screen Recording permission for the calling terminal — when the reference terminal, its config or an app version changes.
- `cargo xtask compare [app...]` — renders the app scene named after each reference in `references/` and prints its size, the share of pixels that differ by more than 8 per channel and the mean channel difference, writing `snapshots/out/compare/<app>-diff.png` (red: changed, blue: outside the shared area); apps without a scene are listed as such; it reports and never fails on differences — when checking how close the app renders to the reference terminal.
- `cargo xtask compare <app> --image <png>` — the same comparison against any screenshot, for example one taken by hand of the running app.
