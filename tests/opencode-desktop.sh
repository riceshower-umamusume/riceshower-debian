#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
manifest="$root/apps/opencode-desktop.toml"
installer="$root/scripts/install-opencode-desktop.sh"
source="$root/src/apps.rs"
test -f "$manifest"
test -f "$installer"
grep -q 'kind = "github-deb"' "$manifest"
grep -q 'releases?per_page=100' "$manifest"
grep -q 'opencode-desktop-linux-amd64.deb' "$manifest"
grep -q 'opencode-desktop-linux-arm64.deb' "$manifest"
grep -q 'install-app opencode-desktop' "$installer"
grep -q "startswith('v2.')" "$source"
grep -q 'SHA256' "$source"
grep -q 'dpkg-deb' "$source"
if grep -q '@opencode/cli' "$manifest" "$installer"; then
  printf '%s\n' "OpenCode Desktop integration must not install the CLI" >&2
  exit 1
fi
printf '%s\n' "OpenCode Desktop contract passed"
