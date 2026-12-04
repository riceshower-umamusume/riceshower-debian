#!/usr/bin/env bash
set -Eeuo pipefail
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
bin_dir="$tmp/build output"
data_root="$tmp/source tree"
home_dir="$tmp/home with spaces"
xdg_dir="$tmp/xdg data with spaces"
mkdir -p "$bin_dir" "$home_dir" "$xdg_dir"
for binary in riceshower riceshower-gui; do
  printf '#!/bin/sh\nexit 0\n' > "$bin_dir/$binary"
  chmod 0755 "$bin_dir/$binary"
done
for directory in manifest dotfiles profiles apps scripts; do
  mkdir -p "$data_root/$directory"
done
printf 'fixture\n' > "$data_root/manifest/ecosystem.toml"
printf 'fixture\n' > "$data_root/apps/example.toml"
HOME="$home_dir" XDG_DATA_HOME="$xdg_dir" bash "$root/scripts/install-riceshower-app.sh" \
  --bin-dir "$bin_dir" \
  --data-root "$data_root"
test -x "$home_dir/.local/bin/riceshower"
test -x "$home_dir/.local/bin/riceshower-gui"
test -f "$xdg_dir/riceshower/manifest/ecosystem.toml"
test -f "$xdg_dir/riceshower/apps/example.toml"
grep -Fq "Exec=\"$home_dir/.local/bin/riceshower-gui\"" "$xdg_dir/applications/riceshower.desktop"
grep -Fq 'Icon=applications-system' "$xdg_dir/applications/riceshower.desktop"
printf 'RiceShower user-local CLI/GUI bundle installation test passed\n'
