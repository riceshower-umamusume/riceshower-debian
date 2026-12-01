#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
manifest="$root/apps/opencode-desktop.toml"
installer="$root/scripts/install-opencode-desktop.sh"
test -f "$manifest"
test -f "$installer"
grep -q 'kind = "desktop_deb"' "$manifest"
grep -q 'https://opencode.ai/update/api/latest/desktop/opencode/opencode-desktop-linux-amd64.deb' "$manifest"
grep -q 'https://opencode.ai/update/api/latest/desktop/opencode/opencode-desktop-linux-arm64.deb' "$manifest"
grep -q 'install-app opencode-desktop' "$installer"
grep -q 'dpkg-deb' "$root/src/apps.rs"
if grep -q '@opencode/cli' "$manifest" "$installer"; then
  printf '%s\n' "OpenCode Desktop integration must not install the CLI" >&2
  exit 1
fi
printf '%s\n' "OpenCode Desktop contract passed"
