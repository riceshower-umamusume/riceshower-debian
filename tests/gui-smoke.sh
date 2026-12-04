#!/usr/bin/env bash
set -Eeuo pipefail
binary="$1"
output_dir="$2"
if [[ -z "$binary" || -z "$output_dir" ]]; then
  printf 'usage: gui-smoke.sh GUI_BINARY OUTPUT_DIR\n' >&2
  exit 2
fi
mkdir -p "$output_dir"
capture_window() {
  local mode="$1"
  local title="$2"
  local name="$3"
  local output="$output_dir/$name.png"
  local log="$output_dir/$name.log"
  xvfb-run -a -s '-screen 0 1280x900x24 +extension GLX' sh -c '
    export LIBGL_ALWAYS_SOFTWARE=1
    "$1" "$2" >"$3" 2>&1 &
    app_pid=$!
    sleep 6
    if ! kill -0 "$app_pid" 2>/dev/null; then
      cat "$3" >&2
      exit 1
    fi
    if ! xwininfo -root -tree | grep -Fq "$4"; then
      cat "$3" >&2
      exit 1
    fi
    import -window root "$5"
    kill "$app_pid" 2>/dev/null || true
    wait "$app_pid" 2>/dev/null || true
  ' sh "$binary" "$mode" "$log" "$title" "$output"
  test -s "$output"
}
capture_window "" "RiceShower" "main-window"
capture_window "--askpass" "RiceShower authorization" "sudo-askpass"
printf 'RiceShower GUI and graphical sudo prompt screenshots captured\n'
