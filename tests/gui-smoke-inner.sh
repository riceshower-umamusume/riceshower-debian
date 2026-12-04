#!/usr/bin/env sh
set -eu
binary="$1"
mode="$2"
log="$3"
title="$4"
output="$5"
export LIBGL_ALWAYS_SOFTWARE=1
"$binary" "$mode" >"$log" 2>&1 &
app_pid=$!
sleep 6
if ! kill -0 "$app_pid" 2>/dev/null; then
  cat "$log" >&2
  exit 1
fi
if ! xwininfo -root -tree | grep -Fq "$title"; then
  cat "$log" >&2
  exit 1
fi
import -window root "$output"
kill "$app_pid" 2>/dev/null || true
wait "$app_pid" 2>/dev/null || true
