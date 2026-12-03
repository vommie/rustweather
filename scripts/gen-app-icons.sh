#!/usr/bin/env bash
# Renders the app icon in every size the desktop needs: packaging/rustweather-small.svg (a simpler drawing that stays
# clear at small sizes) up to 24 px, packaging/rustweather.svg above. The PNGs are committed, so a normal build does not
# need this; run it after changing an SVG. Needs `rsvg-convert` (package librsvg).
set -euo pipefail
cd "$(dirname "$0")/.."
command -v rsvg-convert >/dev/null || { echo "rsvg-convert is missing: sudo pacman -S librsvg" >&2; exit 1; }
mkdir -p packaging/icons
for s in 16 22 24 32 48 64 128 256 512; do
  svg=packaging/rustweather.svg
  [ "$s" -le 24 ] && svg=packaging/rustweather-small.svg
  rsvg-convert -w "$s" -h "$s" "$svg" -o "packaging/icons/rustweather-$s.png"
done
echo "icons written to packaging/icons"
