# 0002 · Use libghostty-vt for terminal emulation

- Status: proposed
- Date: 2026-12-15

## Context and Problem Statement

The terminal needs a VT emulation library: a parser and screen state that `rune::grid` (ADR 0001) can draw. Daily use needs the kitty keyboard protocol, kitty images (file manager previews such as yazi's), correct width for emoji and CJK, OSC 8 links and OSC 133 prompt marks, and it must keep up with heavy output.

## Considered Options

- libghostty-vt via the `ghostty-vt` crate 0.9 — chosen.
- alacritty_terminal 0.26 — pure Rust and `Send`, but it has no kitty images and no OSC 133, measures width per codepoint (emoji ZWJ sequences split), leaves the kitty key encoder to the app, and its parser falls behind under sustained output. It stays the fallback.

## Decision Outcome

Chosen option: "libghostty-vt", because it covers every protocol above and keeps up with heavy output.

Both engines were tested on the same prototype: the terminal state on its own thread sending plain rows to a 200×60 `rune::grid`. Lag is how far the screen trails the PTY output: from the first byte read in a batch to the frame that drew it.

| Case | Engine | Frame cost p50 / p99 | Lag p50 / p99 |
|---|---|---|---|
| `cat` of 263 MB | libghostty-vt | 3.0 / 4.6 ms | 49 / 106 ms |
| | alacritty_terminal | 3.7 / 4.4 ms | 182 / 321 ms |
| Dense emoji and CJK lines | libghostty-vt | 7.2 / 23.5 ms | 65 / 174 ms |
| | alacritty_terminal | 6.5 / 12.8 ms | 272 / 516 ms |
| Resize every 0.5 s while streaming | libghostty-vt | 2.7 / 3.5 ms | 33 / 65 ms |
| | alacritty_terminal | 3.0 / 4.0 ms | 3.4 / 5.6 s |

End to end with libghostty-vt:

- yazi image previews render: yazi uses kitty Unicode placeholders, which libghostty resolves into image placements with crop rects.
- zsh's OSC 133 marks (prompt, input, command start and end) are readable per cell, per row and at the cursor.

Conclusion: frame cost is about the same for both engines, but under sustained output alacritty_terminal falls seconds behind, and only libghostty-vt has kitty images and OSC 133.

## Consequences

- The terminal handles are `!Send`, so the terminal state lives on its own thread together with the PTY reader. It parses and sends the UI plain rows (text, spans, fills, image rects). The UI thread only builds grid rows and never parses.
- Pin `ghostty-vt` to an exact version: it is pre-1.0, a single-maintainer fork, and warns about breaking changes. The libghostty C API is 1.0, so our own bindgen `-sys` crate is the way out if the fork stalls.
- Building it needs the prebuilt static library on macOS (Zig 0.17 elsewhere).
- Kitty images still need real work: one texture per image with source rects, layers and z-order, memory limits.
- The OSC 133 exit status (`D;<status>`) is not exposed by the binding.
- Apache-2.0 crate over MIT libghostty.
