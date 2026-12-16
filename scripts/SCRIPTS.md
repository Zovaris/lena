# Scripts

One line per script: name — what — when.

- `cargo xtask snapshot` — renders every app scene headless and compares it with the reference PNG in `snapshots/` (tolerance: 8 per channel, 0.1% of pixels) — before a UI change lands, and in CI.
- `cargo xtask snapshot --update` — rewrites the reference PNGs from the current render — when a UI change is intended.
