#!/bin/bash
# Measures the frame rate a Lena.app reaches while a shell streams output.
#
#   scripts/bench/frames.sh [--run CMD] [--seconds N] path/to/Lena.app
#
# Launches a new instance of the given bundle with `open -n -g` (in the background, so it does
# not take focus) under an empty, throwaway HOME, with `LENA_FRAME_LOG` pointing at a file in it.
# The first shell runs CMD (default: `yes | head -n 3000000`, which scrolls the screen every
# frame) from the throwaway .zshrc; once it ends, the frames drawn while it ran are summarised:
#
#   refresh_hz   the display's refresh rate, as the display link reported it
#   frames       frames drawn while the command ran, and over how many seconds
#   fps          frames per second achieved
#   interval     p50 / p95 / p99 / max gap between frame starts, in ms
#   cpu          p50 / p95 / p99 / max CPU time per frame (build and encode), in ms
#   dropped      gaps longer than 1.5x the refresh interval, and their share
#   skipped      frames the window did not draw because it was covered (shown when any were)
#
# The window must be on screen: with the screen locked or the window fully covered macOS draws
# nothing, and the script says so instead of reporting numbers.
#
# It then kills the instance it started (and only that one) and removes the temporary HOME.
set -euo pipefail

seconds=120
run="yes | head -n 3000000"
while [ $# -gt 1 ]; do
    case "$1" in
        --run) run="$2"; shift 2 ;;
        --seconds) seconds="$2"; shift 2 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
done
app="${1:?usage: frames.sh [--run CMD] [--seconds N] path/to/Lena.app}"
app="$(cd "$app" && pwd -P)"
exe="$app/Contents/MacOS/lena"
[ -x "$exe" ] || { echo "no executable at $exe" >&2; exit 1; }

if pgrep -f "^$exe" >/dev/null; then
    echo "an instance of $app is already running; use another copy of the bundle" >&2
    exit 1
fi

home="$(mktemp -d -t lena-frames)"
mkdir -p "$home/.config"
log="$home/frames.log"
cleanup() {
    local pids
    pids="$(pgrep -f "^$exe" || true)"
    for pid in $pids; do
        pkill -TERM -P "$pid" 2>/dev/null || true
        kill -TERM "$pid" 2>/dev/null || true
    done
    for _ in $(seq 1 50); do
        pgrep -f "^$exe" >/dev/null || break
        sleep 0.1
    done
    /bin/rm -rf "$home" 2>/dev/null || { sleep 1; /bin/rm -rf "$home"; }
}
trap cleanup EXIT

# Only the shell inside Lena has TERM set; the login environment probe does not. The marks are
# the frame log's clock: its size when the command starts and ends.
cat >>"$home/.zshrc" <<RC
if [ -n "\$TERM" ] && [ ! -e "$home/started" ]; then
    sleep 1
    wc -l <"$log" >"$home/started" 2>/dev/null || echo 0 >"$home/started"
    $run
    wc -l <"$log" >"$home/done.tmp"; mv "$home/done.tmp" "$home/done"
fi
RC
open -n -g --env HOME="$home" --env XDG_CONFIG_HOME="$home/.config" --env SHELL=/bin/zsh \
    --env ZDOTDIR="$home" --env LENA_FRAME_LOG="$log" "$app"

for _ in $(seq 1 $((seconds * 10))); do
    [ -e "$home/done" ] && break
    sleep 0.1
done
[ -e "$home/done" ] || { echo "the output did not finish in ${seconds}s" >&2; exit 1; }
# The log is written in batches: give the last one time to land.
sleep 2

from="$(tr -d ' ' <"$home/started")"
to="$(tr -d ' ' <"$home/done")"
awk -v from="$from" -v to="$to" '
    NR > from && NR <= to && $1 == "#" { skip++; why[$3]++; next }
    NR > from + 1 && NR <= to && $2 != "-" {
        n++; iv[n] = $2; cpu[n] = $3; span += $2
        if ($4 != "-") hz = $4
    }
    function pct(a, k, p,   i) { i = int(k * p + 0.5); if (i < 1) i = 1; if (i > k) i = k; return a[i] }
    function sorted(src, dst, k,   i, j, t) {
        for (i = 1; i <= k; i++) dst[i] = src[i]
        for (i = 2; i <= k; i++) { t = dst[i]; for (j = i - 1; j > 0 && dst[j] > t; j--) dst[j + 1] = dst[j]; dst[j + 1] = t }
    }
    END {
        if (n < 2) {
            printf "no frames were drawn while the command ran (%d skipped:", skip
            for (r in why) printf " %s %d", r, why[r]
            print "); is the screen locked or the window covered?"
            exit 1
        }
        if (hz == "") hz = 60
        budget = 1000 / hz
        for (i = 1; i <= n; i++) if (iv[i] > 1.5 * budget) drop++
        sorted(iv, si, n); sorted(cpu, sc, n)
        printf "refresh_hz   %s (%.2f ms)\n", hz, budget
        printf "frames       %d in %.2f s\n", n, span / 1000
        printf "fps          %.1f\n", n / (span / 1000)
        printf "interval     p50 %.2f  p95 %.2f  p99 %.2f  max %.2f ms\n", pct(si, n, .5), pct(si, n, .95), pct(si, n, .99), si[n]
        printf "cpu          p50 %.2f  p95 %.2f  p99 %.2f  max %.2f ms\n", pct(sc, n, .5), pct(sc, n, .95), pct(sc, n, .99), sc[n]
        printf "dropped      %d (%.1f%%)\n", drop, 100 * drop / n
        if (skip) printf "skipped      %d (window covered or occluded)\n", skip
    }' "$log"
