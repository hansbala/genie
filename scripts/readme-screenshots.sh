#!/usr/bin/env bash
# Render the README's screenshots (docs/images/*.jpg) headless: each scene over a grey backdrop,
# dark mode, with Genie's default settings (not yours), cropped to the window plus a margin.
#
#   scripts/readme-screenshots.sh            # all
#   scripts/readme-screenshots.sh emoji      # just one
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build -q -j 4
bin=target/debug/genie
work=target/readme-shots
out=docs/images
mkdir -p "$work/config/genie" "$out"
# Defaults, except no file search (so none of your file names show) and window management on
# (it's off by default) for its screenshot.
printf 'require("genie").setup { files = { enabled = false }, windows = { enabled = true } }\n' \
  > "$work/config/genie/init.lua"
magick -size 2000x1700 gradient:'#7a7b80'-'#3c3d42' "$work/backdrop.png"

# name  scene  [window]
shots=(
  "search showcase"
  "apps apps"
  "paths paths"
  "clipboard clipboard-image"
  "calculator calc"
  "emoji emoji-search"
  "golinks golinks"
  "web web"
  "windows windows"
  "history history-search"
  "system system"
  "settings system-settings"
  "welcome hello welcome"
)

for shot in "${shots[@]}"; do
  read -r name scene window <<<"$shot"
  [[ $# -gt 0 && " $* " != *" $name "* ]] && continue
  args=(--scene "$scene" --snap "$work/$name.png" --size 1000x850 --desktop "$work/backdrop.png" --theme dark)
  [[ -n ${window:-} ]] && args+=(--window "$window")
  XDG_CONFIG_HOME="$PWD/$work/config" "$bin" "${args[@]}" >/dev/null 2>&1
  # The window's bounds: where the render differs from the bare backdrop (shadow included).
  box=$(magick "$work/$name.png" "$work/backdrop.png" -compose difference -composite \
    -colorspace gray -threshold 4% -format '%@' info:)
  read -r w h x y < <(sed -E 's/([0-9]+)x([0-9]+)\+([0-9]+)\+([0-9]+)/\1 \2 \3 \4/' <<<"$box")
  pad=64
  x=$((x > pad ? x - pad : 0)); y=$((y > pad ? y - pad : 0))
  magick "$work/$name.png" -crop "$((w + 2 * pad))x$((h + 2 * pad))+$x+$y" +repage \
    -quality 88 "$out/$name.jpg"
  echo "$out/$name.jpg  $(magick identify -format '%wx%h' "$out/$name.jpg")"
done
