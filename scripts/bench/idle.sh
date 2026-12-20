#!/bin/bash
# Measures what a Lena.app costs while it sits idle, or while a shell prints a lot.
#
#   scripts/bench/idle.sh [--seconds N] [--hidden] [--repo] [--tabs N] [--scroll | --run CMD]
#                         path/to/Lena.app
#
# Launches a new instance of the given bundle with `open -n -g` (in the background, so it does not
# take focus; `--hidden` launches it hidden instead) under an empty, throwaway HOME, so it never
# reads or writes your config, sessions or history. After a settle period it samples every process
# running that bundle's executable (the window and, when sessions persist, its session server)
# over N seconds (default 60) and prints:
#
#   cpu_time_s   CPU seconds used during the window (`ps -o time=` delta)
#   cpu_avg_pct  that as a share of one core
#   idle_wakeups idle wakeups during the window (`top`'s IDLEW delta), when top reports it
#   footprint    the window process's phys_footprint at the end (`footprint`)
#   server       the session server's phys_footprint, when sessions persist (`--tabs`)
#
# `--repo` starts the shell in a throwaway git repository, so the status bar's git state is read.
#
# `--scroll` makes the first shell run `yes | head -n 2000000` as it starts (from the throwaway
# HOME's .zshrc) and measures from launch until that command ends instead: the CPU time, its
# average over the run and the wall time the command took (`scroll_s`), to catch throughput
# regressions. Nothing is typed and the window never takes focus. `--run CMD` does the same with
# another command, such as `seq 10000000` or `cat` of a big file.
#
# `--tabs N` opens N tabs instead of one: it turns `persist-sessions` on and leaves a saved layout
# of N shell tabs for the instance to restore, so the footprint shows what each extra tab costs.
#
# It then kills the instance it started (and only that one) and removes the temporary HOME.
set -euo pipefail

seconds=60
settle=15
hidden=0
scroll=0
run="yes | head -n 2000000"
repo=0
tabs=1
while [ $# -gt 1 ]; do
    case "$1" in
        --seconds) seconds="$2"; shift 2 ;;
        --hidden) hidden=1; shift ;;
        --scroll) scroll=1; shift ;;
        --run) scroll=1; run="$2"; shift 2 ;;
        --tabs) tabs="$2"; shift 2 ;;
        --repo) repo=1; shift ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
done
app="${1:?usage: idle.sh [--seconds N] [--hidden] [--repo] [--tabs N] [--scroll | --run CMD] path/to/Lena.app}"
app="$(cd "$app" && pwd -P)"
exe="$app/Contents/MacOS/lena"
[ -x "$exe" ] || { echo "no executable at $exe" >&2; exit 1; }

home="$(mktemp -d -t lena-bench)"
mkdir -p "$home/.config"
cleanup() {
    local pids
    pids="$(pgrep -f "^$exe" || true)"
    for pid in $pids; do
        pkill -TERM -P "$pid" 2>/dev/null || true
        kill -TERM "$pid" 2>/dev/null || true
    done
    # Its shells may still be writing into the throwaway HOME for a moment.
    for _ in $(seq 1 50); do
        pgrep -f "^$exe" >/dev/null || break
        sleep 0.1
    done
    rm -rf "$home" 2>/dev/null || { sleep 1; rm -rf "$home"; }
}
trap cleanup EXIT

if pgrep -f "^$exe" >/dev/null; then
    echo "an instance of $app is already running; use another copy of the bundle" >&2
    trap - EXIT
    rm -rf "$home"
    exit 1
fi

flag=-g
[ "$hidden" = 1 ] && flag=-j
if [ "$repo" = 1 ]; then
    mkdir "$home/repo"
    git -C "$home/repo" init -q
    echo idle >"$home/repo/README"
    git -C "$home/repo" add README
    git -C "$home/repo" -c user.name=bench -c user.email=bench@localhost commit -qm init
    echo "cd '$home/repo'" >>"$home/.zshrc"
fi
if [ "$scroll" = 1 ]; then
    # Only the shell inside Lena has TERM set; the login environment probe does not.
    cat >>"$home/.zshrc" <<RC
if [ -n "\$TERM" ] && [ ! -e "$home/started" ]; then
    touch "$home/started"
    $run
    touch "$home/done"
fi
RC
fi
if [ "$tabs" -gt 1 ]; then
    mkdir -p "$home/.config/lena"
    echo "persist-sessions = on" >"$home/.config/lena/config"
    layout="$home/Library/Application Support/lena/layout"
    mkdir -p "$(dirname "$layout")"
    {
        printf 'terminal-layout 1\nactive 0\n'
        for i in $(seq 1 "$tabs"); do
            printf 'tab -\nlayout 1 2 0 - L1\npane 1 - shell - -\n'
        done
    } >"$layout"
fi
open -n $flag --env HOME="$home" --env XDG_CONFIG_HOME="$home/.config" --env SHELL=/bin/zsh \
    --env ZDOTDIR="$home" "$app"

main=""
for _ in $(seq 1 100); do
    main="$(pgrep -f "^$exe\$" | head -n 1 || true)"
    [ -n "$main" ] && break
    sleep 0.1
done
[ -n "$main" ] || { echo "Lena did not start" >&2; exit 1; }
[ "$scroll" = 1 ] || sleep "$settle"

# CPU time as [[dd-]hh:]mm:ss.cc, summed over every process of this bundle.
cpu() {
    pgrep -f "^$exe" | xargs ps -o time= -p | awk '{
        n = split($1, a, /[-:]/); s = 0
        for (i = 1; i <= n; i++) s = s * 60 + a[i]
        t += s
    } END { printf "%.2f", t }'
}
wakeups() {
    local w=0 n
    for pid in $(pgrep -f "^$exe"); do
        n="$(/usr/bin/top -l 1 -stats pid,idlew -pid "$pid" 2>/dev/null \
            | awk -v p="$pid" '$1 == p { print $2 }')"
        w=$((w + ${n:-0}))
    done
    echo "$w"
}

if [ "$scroll" = 1 ]; then
    # Measured from launch: everything the instance did to start and print the output.
    cpu0=0; wake0=0; t0="$(date +%s)"
    for _ in $(seq 1 $((seconds * 10))); do
        [ -e "$home/done" ] && break
        sleep 0.1
    done
    [ -e "$home/done" ] || { echo "the output did not finish in ${seconds}s" >&2; exit 1; }
    awk -v a="$(stat -f %Fm "$home/started")" -v b="$(stat -f %Fm "$home/done")" \
        'BEGIN { printf "scroll_s     %.2f\n", b - a }'
    sleep 1
else
    cpu0="$(cpu)"; wake0="$(wakeups)"; t0="$(date +%s)"
    sleep "$seconds"
fi
cpu1="$(cpu)"; wake1="$(wakeups)"; t1="$(date +%s)"
[ "$t1" -gt "$t0" ] || t1=$((t0 + 1))
fp="$(footprint --pid "$main" 2>/dev/null | awk '/phys_footprint:/ { print $2, $3; exit }')"
server="$(pgrep -f "^$exe .+" | head -n 1 || true)"
sfp=""
[ -n "$server" ] && sfp="$(footprint --pid "$server" 2>/dev/null | awk '/phys_footprint:/ { print $2, $3; exit }')"

awk -v a="$cpu0" -v b="$cpu1" -v w0="$wake0" -v w1="$wake1" -v t0="$t0" -v t1="$t1" -v fp="$fp" -v sfp="$sfp" \
    -v app="$app" 'BEGIN {
    d = b - a; s = t1 - t0
    printf "app          %s\n", app
    printf "seconds      %d\n", s
    printf "cpu_time_s   %.2f\n", d
    printf "cpu_avg_pct  %.2f\n", 100 * d / s
    printf "idle_wakeups %d (%.1f/s)\n", w1 - w0, (w1 - w0) / s
    printf "footprint    %s\n", fp
    if (sfp != "") printf "server       %s\n", sfp
}'
