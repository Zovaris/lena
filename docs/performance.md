# Long output

Frame cost and throughput with heavy output, measured headless with the frame profile:

```sh
cargo build --release --features frame-profile
RUNE_FRAME_LOG=flood.jsonl target/release/terminal --scene flood --snap flood.png --realtime --at 20
```

`flood` runs `seq 1 1000000` (6.9 MB); `flood-cat` prints about 56 MB of long colored lines with
`cat`. Busy is the time from the first frame to the last one that drew new rows; frame cost is
over those frames. Three runs each on an Apple Silicon MacBook, 121×32 grid.

| Scene | Build | Busy | Frame cost p50 / p99 | Frames over 8.33 ms |
|---|---|---|---|---|
| `flood` | before scrollback | 0.73–0.78 s | 0.36–0.38 / 0.54–0.64 ms | 0 |
| | 10 000 rows of scrollback | 0.77–0.97 s | 0.24–0.55 / 0.50–2.99 ms | 0 |
| `flood-cat` | before scrollback | 0.28–0.33 s | 0.37–0.46 / 0.77–1.18 ms | 0 |
| | 10 000 rows of scrollback | 0.33–0.35 s | 0.37–0.48 / 0.72–1.05 ms | 0 |

Every frame stays far inside the 120 Hz budget: the terminal thread parses for at most 4 ms
between batches and sends only the rows that changed, and a search over the scrollback runs in
steps of at most 2 ms between batches.
