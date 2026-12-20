#!/bin/bash
# Measures how long a Lena.app takes to launch: to its first frame and to the shell's prompt.
#
#   scripts/bench/startup.sh [--runs N] [--log] path/to/Lena.app
#
# Launches a new instance of the bundle N times (default 5) with `open -n -g`, each under an
# empty, throwaway HOME (so it never reads or writes your config, sessions or history) and with
# `LENA_STARTUP_LOG` pointing at a file there. Lena writes that log once the prompt is drawn (see
# app/src/services/startup.rs); the script waits for it, kills the instance it started (and only
# that one) and prints, per run and as the median over the runs, in milliseconds:
#
#   login_env    the login shell reporting its environment before Lena relaunched with it
#   first_frame  process start to the first frame drawn
#   prompt       process start to the first frame that shows the shell's output
#   open_prompt  `open` returning to the log being written (Launch Services, the login
#                environment and the relaunch included), the closest to what a person waits
#
# `--log` also prints every step of each run's log.
set -euo pipefail

runs=5
show=0
while [ $# -gt 1 ]; do
    case "$1" in
        --runs) runs="$2"; shift 2 ;;
        --log) show=1; shift ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
done
app="${1:?usage: startup.sh [--runs N] [--log] path/to/Lena.app}"
app="$(cd "$app" && pwd -P)"
exe="$app/Contents/MacOS/lena"
[ -x "$exe" ] || { echo "no executable at $exe" >&2; exit 1; }
if pgrep -f "^$exe" >/dev/null; then
    echo "an instance of $app is already running; use another copy of the bundle" >&2
    exit 1
fi

home=""
stop() {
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
    [ -z "$home" ] || rm -rf "$home" 2>/dev/null || { sleep 1; rm -rf "$home"; }
    home=""
}
trap stop EXIT

now_ms() { perl -MTime::HiRes=time -e 'printf "%.0f", time * 1000'; }
step() { awk -v s="$2" '$2 == s { print $1; exit }' "$1"; }

results="$(mktemp -t lena-startup)"
for i in $(seq 1 "$runs"); do
    home="$(mktemp -d -t lena-bench)"
    mkdir -p "$home/.config"
    log="$home/startup.log"
    t0="$(now_ms)"
    open -n -g --env HOME="$home" --env XDG_CONFIG_HOME="$home/.config" --env SHELL=/bin/zsh \
        --env ZDOTDIR="$home" --env LENA_STARTUP_LOG="$log" "$app"
    for _ in $(seq 1 300); do
        grep -q ' lena.prompt$' "$log" 2>/dev/null && break
        sleep 0.05
    done
    grep -q ' lena.prompt$' "$log" 2>/dev/null || { echo "run $i: no prompt within 15s" >&2; exit 1; }
    t1="$(perl -MTime::HiRes=stat -e 'printf "%.0f", (stat shift)[9] * 1000' "$log")"
    login="$(step "$log" login_env)"
    frame="$(step "$log" lena.first_frame)"
    prompt="$(step "$log" lena.prompt)"
    printf 'run %d: login_env %s first_frame %s prompt %s open_prompt %d\n' \
        "$i" "${login:--}" "$frame" "$prompt" $((t1 - t0))
    echo "${login:-0} $frame $prompt $((t1 - t0))" >>"$results"
    [ "$show" = 0 ] || sed 's/^/    /' "$log"
    stop
done

median() { cut -d' ' -f"$1" "$results" | sort -n | awk '{ v[NR] = $1 } END { print v[int((NR + 1) / 2)] }'; }
printf 'median (ms) over %d runs\n' "$runs"
printf '  login_env    %s\n' "$(median 1)"
printf '  first_frame  %s\n' "$(median 2)"
printf '  prompt       %s\n' "$(median 3)"
printf '  open_prompt  %s\n' "$(median 4)"
rm -f "$results"
