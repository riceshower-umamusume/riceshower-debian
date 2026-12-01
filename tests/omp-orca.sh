#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
omp="$root/apps/oh-my-pi.toml"
orca="$root/apps/orca.toml"
source="$root/src/apps.rs"
test -f "$omp"
test -f "$orca"
grep -q 'id = "oh-my-pi"' "$omp"
grep -q 'kind = "upstream_installer"' "$omp"
grep -q 'https://raw.githubusercontent.com/can1357/oh-my-pi/main/scripts/install.sh' "$omp"
grep -q -- '--source' "$omp"
grep -q -- '--ref' "$omp"
grep -q 'verify_command = \["omp", "--version"\]' "$omp"
grep -q 'id = "orca"' "$orca"
grep -q 'kind = "appimage_latest"' "$orca"
grep -q 'https://github.com/stablyai/orca/releases/latest/download/orca-linux.AppImage' "$orca"
grep -q 'https://github.com/stablyai/orca/releases/latest/download/orca-linux-arm64.AppImage' "$orca"
grep -q 'appimage_latest' "$source"
grep -q 'upstream_installer' "$source"
grep -q 'install-app oh-my-pi' "$root/README.md"
grep -q 'install-app orca' "$root/README.md"
if grep -q 'kind = "desktop_deb"' "$orca"; then
  printf '%s\n' "Orca should use the self-updating official AppImage on Linux" >&2
  exit 1
fi
printf '%s\n' "Oh My Pi + Orca integration contract passed"
