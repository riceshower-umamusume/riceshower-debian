#!/usr/bin/env bash
set -Eeuo pipefail
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
binary="$1"
output_dir="$2"
if [[ -z "$binary" || -z "$output_dir" ]]; then
  printf 'usage: gui-smoke.sh GUI_BINARY OUTPUT_DIR\n' >&2
  exit 2
fi
case "$binary" in
  /*) ;;
  *) binary="$PWD/$binary" ;;
esac
mkdir -p "$output_dir"
capture_window() {
  local mode="$1"
  local title="$2"
  local name="$3"
  local output="$output_dir/$name.png"
  local log="$output_dir/$name.log"
  xvfb-run -a -s '-screen 0 1280x900x24 +extension GLX' \
    sh "$root/tests/gui-smoke-inner.sh" "$binary" "$mode" "$log" "$title" "$output"
  test -s "$output"
}
capture_window "" "RiceShower" "main-window"
capture_window "--askpass" "RiceShower authorization" "sudo-askpass"
printf 'RiceShower GUI and graphical sudo prompt screenshots captured\n'
