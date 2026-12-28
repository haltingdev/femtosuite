#!/usr/bin/env bash
# The icons phones show for an installed app, as PNG in
# crates/tiny-ui/assets/app-icons (ADR 105):
#
#   scripts/app-icons.sh            # draw them again
#
# Each is the app's glyph from the shared sprite in white on the darker of
# its two colours in suite.css. The glyph keeps to the middle, so that a
# phone can cut the square into any shape. Needs rsvg-convert (librsvg);
# the files are checked in, so only a changed icon needs this script.
set -euo pipefail

cd "$(dirname "$0")/.."

REGISTRY=crates/tiny-core/src/config.rs
SPRITE=crates/tiny-ui/styles/icons.svg
CSS=crates/tiny-ui/styles/suite.css
OUT=crates/tiny-ui/assets/app-icons

command -v rsvg-convert >/dev/null || { echo "app-icons: rsvg-convert is missing (brew install librsvg)" >&2; exit 1; }

# Id and glyph of every app, from the registry SUITE_APPS.
apps=$(sed -n 's/^    ("\([a-z]*\)", "[^"]*", "[^"]*", "\(i-[a-z-]*\)"),$/\1 \2/p' "$REGISTRY")
[ -n "$apps" ] || { echo "app-icons: no apps found in $REGISTRY" >&2; exit 1; }

sprite=$(<"$SPRITE")
while read -r app glyph; do
  colour=$(sed -n "s/^\[data-app=\"$app\"\].*--suite-signal-ink: \(#[0-9a-f]*\);.*/\1/p" "$CSS")
  case "$sprite" in
    *"<symbol id=\"$glyph\""*) shapes=${sprite#*"<symbol id=\"$glyph\""} ;;
    *) shapes="" ;;
  esac
  shapes=${shapes#*>}
  shapes=${shapes%%"</symbol>"*}
  [ -n "$colour" ] && [ -n "$shapes" ] || { echo "app-icons: no colour or glyph for $app" >&2; exit 1; }
  # 24 units of glyph, scaled to half of a 512 square, in the middle.
  svg="<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 512 512\"><rect width=\"512\" height=\"512\" fill=\"$colour\"/><g transform=\"translate(128 128) scale(10.6667)\" fill=\"none\" stroke=\"#fff\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\">$shapes</g></svg>"
  for size in 180 192 512; do
    rsvg-convert -w "$size" -h "$size" -o "$OUT/$app-$size.png" <<<"$svg"
  done
done <<<"$apps"
