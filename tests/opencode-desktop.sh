#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
manifest="$root/apps/opencode-desktop.toml"
installer="$root/scripts/install-opencode-desktop.sh"
source="$root/src/apps.rs"
test -f "$manifest"
test -f "$installer"
grep -q 'kind = "desktop_deb"' "$manifest"
grep -q 'https://opencode.ai/update/api/latest/desktop/opencode/opencode-desktop-linux-amd64.deb' "$manifest"
grep -q 'https://opencode.ai/update/api/latest/desktop/opencode/opencode-desktop-linux-arm64.deb' "$manifest"
grep -q 'install-app opencode-desktop' "$installer"
grep -q 'fn install_desktop_deb' "$source"
grep -q 'dpkg-deb' "$source"
grep -q 'package_name.trim() != "opencode"' "$source"
grep -q 'package_arch.trim() != arch' "$source"
if grep -q '@opencode/cli\|github_release_api\|github-deb' "$manifest" "$installer" "$source"; then
  printf '%s\n' "OpenCode Desktop integration must use the official desktop app, not the CLI or GitHub release backend" >&2
  exit 1
fi
printf '%s\n' "OpenCode Desktop contract passed"
