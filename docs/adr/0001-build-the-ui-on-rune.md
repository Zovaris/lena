# 0001 · Build the UI on Rune

- Status: proposed
- Date: 2026-12-15

## Context and Problem Statement

The terminal targets macOS and must draw a full-screen monospace grid (200×60 cells and up) at 120 Hz, so each frame must cost under 8.33 ms. Rune renders on the GPU with Metal and can run headless, export PNG screenshots and dump its element tree, which lets automated checks verify the UI. It is pre-release, and its text engine targets UI text, so we had to prove it can hold a terminal grid before building on it.

## Considered Options

- Rune — chosen.
- GPUI (Zed's UI framework) — its terminal rendering is proven in Zed, but it has no headless PNG output or element-tree dump. It stays the fallback.

## Decision Outcome

Chosen option: "Rune", because its `rune::grid` element is built for terminal screens (rows shaped once and cached while unchanged, glyphs in an atlas, terminal accessibility) and a prototype measured inside the 120 Hz budget.

Prototype: a 200×60 `rune::grid` fed by a real PTY, the terminal state on its own thread, `--release`, on a 60 Hz MacBook display. Frame cost is CPU update plus encode per drawn frame.

| Case | Frame cost p50 / p99 |
|---|---|
| `cat` of 263 MB | 3.0 / 4.6 ms |
| `yes \| head -c 2G` | 0.2 / 0.7 ms |
| `btop` | 2.6 / 5.3 ms |
| `cargo build -v` log | 1.8 / 4.3 ms |
| Resize every 0.5 s while streaming | 2.7 / 3.5 ms |
| Dense emoji and CJK lines | 7.2 / 23.5 ms |

Conclusion: every case fits the 8.33 ms budget at p99 except dense emoji and CJK.

## Consequences

- Good: UI changes can be verified headless (screenshots and element tree), and the grid needs no custom renderer.
- Bad: Rune is pre-release and doesn't accept outside contributions, so a bug in `grid` waits on its maintainers. Pin it to an exact revision.
- Open: dense emoji and CJK output goes over budget, because every wide glyph is a pinned cell shaped on its own. Fix it by shaping wide cells in the row line or batching them, or report it upstream.
- Open: confirm 120 fps on a real 120 Hz display at the first release. The test display ran at 60 Hz, so only frame cost was measured. If it doesn't hold, move to GPUI.
