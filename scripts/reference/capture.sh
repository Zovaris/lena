#!/usr/bin/env bash
# Captures the reference screenshots in references/ from WezTerm, using the user's
# WezTerm config with the window chrome, translucency and cursor blink turned off so
# only the terminal grid is captured and pixels are stable between runs.
# Usage: scripts/reference/capture.sh [vim|btop|lazygit|zellij ...]
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cols="${COLS:-100}"
rows="${ROWS:-30}"
settle="${SETTLE:-4}"
out="$root/references"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

swiftc -O "$root/scripts/reference/window-id.swift" -o "$work/window-id"

# A small git repository with fixed history, so lazygit shows the same thing every run.
repo="$work/repo"
git init -q -b main "$repo"
for n in 1 2 3; do
  echo "line $n" >>"$repo/notes.txt"
  git -C "$repo" add notes.txt
  GIT_AUTHOR_DATE="2026-01-0${n}T12:00:00Z" GIT_COMMITTER_DATE="2026-01-0${n}T12:00:00Z" \
    git -C "$repo" -c user.name=reference -c user.email=reference@example.com commit -q -m "docs: add line $n"
done
echo "draft" >"$repo/draft.txt"

# Empty lazygit config that has already shown its first-run popup.
mkdir -p "$work/lazygit"
printf 'startuppopupversion: 5\nlastversion: %s\n' "$(lazygit --version | sed -n 's/.*, version=\([^,]*\),.*/\1/p')" >"$work/lazygit/state.yml"
: >"$work/lazygit/config.yml"

command_for() {
  case "$1" in
    vim) echo "vim -u NONE -c 'syntax on' $root/scripts/reference/fixture.txt" ;;
    btop) echo "btop" ;;
    lazygit) echo "cd $repo && lazygit --use-config-dir $work/lazygit" ;;
    zellij) echo "cd /tmp && PS1='$ ' zellij --session reference options --default-shell /bin/sh --show-startup-tips false --show-release-notes false" ;;
    *) echo "unknown app: $1" >&2; return 1 ;;
  esac
}

capture() {
  local app="$1" cmd pid id
  cmd="$(command_for "$app")"
  wezterm \
    --config initial_cols="$cols" --config initial_rows="$rows" \
    --config window_decorations='"RESIZE"' --config enable_tab_bar=false \
    --config window_background_opacity=1.0 --config macos_window_background_blur=0 \
    --config cursor_blink_rate=0 \
    start --always-new-process -- zsh -c "$cmd" >/dev/null 2>&1 &
  pid=$!
  sleep "$settle"
  id="$("$work/window-id" "$pid")"
  if [ -z "$id" ]; then
    echo "$app: no WezTerm window found" >&2
    kill "$pid" 2>/dev/null || true
    return 1
  fi
  screencapture -x -o -l "$id" "$out/$app.png"
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  [ "$app" = zellij ] && zellij delete-session --force reference >/dev/null 2>&1 || true
  echo "$app: $out/$app.png"
}

apps=("$@")
[ ${#apps[@]} -eq 0 ] && apps=(vim btop lazygit zellij)
for app in "${apps[@]}"; do capture "$app"; done
