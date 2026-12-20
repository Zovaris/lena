#!/bin/sh
# Installs Lena, the macOS terminal:
#   curl -fsSL https://raw.githubusercontent.com/Zovaris/lena/main/install.sh | sh           # latest
#   curl -fsSL https://raw.githubusercontent.com/Zovaris/lena/main/install.sh | sh -s 0.2.0  # pinned
#   ... | sh -s -- --dry-run   # print the plan only
# LENA_VERSION=0.2.0 pins the version too. Downloads Lena-<version>-macos-universal.zip (or the
# arm64 zip on Apple silicon when a release has no universal one) from the GitHub release, checks
# it against the release's checksums.txt, and installs Lena.app to /Applications, or to
# ~/Applications when /Applications is not writable. Lena is not notarized: the installer clears
# the quarantine attribute and signs the app ad hoc if its signature does not verify.
set -eu
repo=Zovaris/lena
limit=${LENA_DOWNLOAD_TIMEOUT:-120}
version=; dry=
for a in "$@"; do
  case $a in
    --dry-run) dry=1 ;;
    -*) echo "lena install: unknown option $a" >&2; exit 2 ;;
    *) version=$a ;;
  esac
done
version=${version:-${LENA_VERSION:-}}
version=${version#v}

say() { echo "lena install: $*" >&2; }
die() { say "$*"; exit 3; }

[ "$(uname -s)" = Darwin ] || die "Lena runs on macOS only"
case "$(uname -m)" in
  arm64|aarch64) arch=arm64 ;;
  x86_64) arch=x86_64 ;;
  *) die "unsupported CPU $(uname -m)" ;;
esac
# A Rosetta shell on Apple silicon reports x86_64; the app should still run natively.
[ "$arch" = x86_64 ] && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || echo 0)" = 1 ] && arch=arm64

case $version in ""|*[!0-9A-Za-z.-]*|.*) [ -z "$version" ] || die "bad version: $version" ;; esac

apps=/Applications
[ -w "$apps" ] || apps=$HOME/Applications

fetch() { curl -fsSL --proto "=https" --proto-redir "=https" --connect-timeout 10 --max-time "$limit" "$@"; }

if [ -z "$version" ]; then
  version=$(fetch -o /dev/null -w '%{url_effective}' "https://github.com/$repo/releases/latest" 2>/dev/null | sed 's|.*/tag/||' || true)
  version=${version#v}
  case $version in ""|*/*) die "can't find the latest release; pass a version: sh -s 0.2.0" ;; esac
fi

if [ -n "$dry" ]; then
  say "dry run, nothing changes"
  say "would download v$version (Lena-$version-macos-universal.zip, for $arch), check its checksum and install $apps/Lena.app"
  exit 0
fi

tmp=$(mktemp -d "${TMPDIR:-/tmp}/lena.XXXXXX"); trap 'rm -rf "$tmp"' EXIT
base="https://github.com/$repo/releases/download/v$version"
fetch -o "$tmp/checksums.txt" "$base/checksums.txt" 2>"$tmp/err" || die "can't download checksums.txt for v$version: $(cat "$tmp/err")"
sum() { awk -v a="$1" '$2 == a || $2 == "*"a {print $1}' "$tmp/checksums.txt"; }

asset="Lena-$version-macos-universal.zip"
if [ -z "$(sum "$asset")" ]; then
  asset="Lena-$version-macos-$arch.zip"
  [ -n "$(sum "$asset")" ] || die "v$version has no build for $arch"
fi
want=$(sum "$asset")

say "downloading v$version ($asset)"
fetch -o "$tmp/$asset" "$base/$asset" 2>"$tmp/err" || die "can't download $asset: $(cat "$tmp/err")"
got=$(shasum -a 256 "$tmp/$asset" | awk '{print $1}')
[ "$want" = "$got" ] || die "checksum mismatch for $asset, not installed"

mkdir -p "$tmp/x"
ditto -x -k "$tmp/$asset" "$tmp/x" || die "can't unpack $asset, not installed"
[ -d "$tmp/x/Lena.app" ] || die "$asset has no Lena.app, not installed"

mkdir -p "$apps"
if [ -d "$apps/Lena.app" ]; then
  pgrep -xq lena && say "Lena is running; quit and reopen it to use v$version"
  rm -rf "$apps/Lena.app" || die "can't replace $apps/Lena.app"
fi
ditto "$tmp/x/Lena.app" "$apps/Lena.app" || die "can't copy Lena.app to $apps"
# Not notarized: clear the quarantine flag so Gatekeeper opens it without the Open Anyway step.
xattr -dr com.apple.quarantine "$apps/Lena.app" 2>/dev/null || true
if ! codesign --verify --deep --strict "$apps/Lena.app" >/dev/null 2>&1; then
  codesign --force --deep --sign - "$apps/Lena.app" >/dev/null 2>&1 || say "can't sign $apps/Lena.app ad hoc; macOS may refuse to open it"
fi
say "installed v$version to $apps/Lena.app"
say "open it with: open -a \"$apps/Lena.app\""
