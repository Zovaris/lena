#!/bin/sh
# Renders packaging/icon.svg into packaging/AppIcon.icns and docs/icon.png (256 px, shown at 128 in the README).
# Needs a Chromium browser (Brave or Chrome) for headless rendering, plus sips and iconutil.
# `cargo xtask bundle` uses the committed .icns, so only rerun this after changing the SVG.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
svg="$root/packaging/icon.svg"
browser=${BROWSER:-}
for b in "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser" \
         "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
         "/Applications/Chromium.app/Contents/MacOS/Chromium"; do
  [ -z "$browser" ] && [ -x "$b" ] && browser=$b
done
[ -n "$browser" ] || { echo "no Chromium browser found; set BROWSER" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
set_dir="$work/AppIcon.iconset"
mkdir -p "$set_dir"

# render <px> <out.png>: draws the SVG at exactly px×px on a transparent background.
render() {
  printf '<html><body style="margin:0;background:transparent"><img src="file://%s" width="%s" height="%s" style="display:block"></body></html>' \
    "$svg" "$1" "$1" > "$work/page.html"
  "$browser" --headless --disable-gpu --hide-scrollbars --default-background-color=00000000 \
    --allow-file-access-from-files --window-size="$1,$1" --screenshot="$2" \
    "file://$work/page.html" >/dev/null 2>&1
  sips -z "$1" "$1" "$2" >/dev/null
}

for px in 16 32 64 128 256 512 1024; do render "$px" "$work/$px.png"; done
for size in 16 32 128 256 512; do
  cp "$work/$size.png" "$set_dir/icon_${size}x${size}.png"
  cp "$work/$((size * 2)).png" "$set_dir/icon_${size}x${size}@2x.png"
done
iconutil -c icns "$set_dir" -o "$root/packaging/AppIcon.icns"
mkdir -p "$root/docs"
cp "$work/256.png" "$root/docs/icon.png"
echo "wrote packaging/AppIcon.icns and docs/icon.png"
