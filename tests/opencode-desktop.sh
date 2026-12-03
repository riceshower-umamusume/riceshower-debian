#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
manifest="$root/apps/opencode-desktop.toml"
installer="$root/scripts/install-opencode-desktop.sh"
source="$root/src/apps.rs"
test -f "$manifest"
test -f "$installer"
grep -q 'kind = "source"' "$manifest"
grep -q 'anomalyco/opencode.git' "$manifest"
grep -q 'git_commit = "6a441e6934d2f124e65394fa489f5650b2223859"' "$manifest"
grep -q 'bun-v1.4.4' "$manifest"
grep -q 'bun install --frozen-lockfile' "$manifest"
grep -q 'packages/cli build --single --baseline' "$manifest"
grep -q 'packages/cli build --single' "$manifest"
grep -q 'packages/desktop build' "$manifest"
grep -q 'electron-builder --linux deb' "$manifest"
grep -q 'dpkg-deb -f' "$manifest"
grep -q 'apt-get install -y' "$manifest"
grep -q 'verify_command' "$manifest"
grep -q 'install-app opencode-desktop' "$installer"
grep -q 'package_name.trim() != "opencode"' "$source"
grep -q 'package_arch.trim() != arch' "$source"
if grep -q 'opencode.ai/update/api/latest/desktop/opencode' "$manifest"; then
  printf '%s\\n' "OpenCode Desktop source manifest must not download an upstream prebuilt .deb" >&2
  exit 1
fi
if grep -q '@opencode/cli' "$installer"; then
  printf '%s\\n' "OpenCode Desktop installer wrapper must not install a separate CLI" >&2
  exit 1
fi
printf '%s\\n' "OpenCode Desktop source-build contract passed"
