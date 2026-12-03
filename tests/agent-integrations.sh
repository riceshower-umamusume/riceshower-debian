#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
check_file() {
  if [ ! -f "$root/apps/$1.toml" ]; then
    printf 'missing app manifest: %s\n' "$1" >&2
    exit 1
  fi
}
check_file hermes-agent
check_file hermes-desktop
check_file harness2
check_file orca
check_file deepseek-harness-desktop
check_file firefox-nightly
grep -q 'id = "hermes-agent"' "$root/apps/hermes-agent.toml"
grep -q 'kind = "upstream_installer"' "$root/apps/hermes-agent.toml"
grep -q 'hermes-agent.nousresearch.com/install.sh' "$root/apps/hermes-agent.toml"
grep -q 'hermes desktop' "$root/apps/hermes-desktop.toml"
grep -q 'unpacked Electron' "$root/apps/hermes-desktop.toml"
if grep -q 'Linux output is an AppImage built locally' "$root/apps/hermes-desktop.toml"; then
  printf '%s\n' "Hermes Desktop source installer must not be documented as an AppImage" >&2
  exit 1
fi
grep -q 'hermes desktop' "$root/docs/app-catalog.md"
grep -q 'unpacked Electron' "$root/docs/app-catalog.md"
if grep -q 'Hermes Desktop on Linux is built locally as an AppImage' "$root/docs/app-catalog.md"; then
  printf '%s\n' "Hermes Desktop catalog docs must distinguish source-built Electron from AppImage" >&2
  exit 1
fi
grep -q 'id = "hermes-desktop"' "$root/apps/hermes-desktop.toml"
grep -q -- '--include-desktop' "$root/apps/hermes-desktop.toml"
grep -q -- '--channel' "$root/apps/hermes-desktop.toml"
grep -Fq 'verify_command = ["sh"' "$root/apps/hermes-desktop.toml"
grep -q 'apps/desktop/release' "$root/apps/hermes-desktop.toml"
grep -q 'id = "harness2"' "$root/apps/harness2.toml"
grep -q 'google-research/harness2.git' "$root/apps/harness2.toml"
grep -q '3.12' "$root/apps/harness2.toml"
grep -q 'tool install --upgrade --python 3.12' "$root/apps/harness2.toml"
grep -q 'id = "orca"' "$root/apps/orca.toml"
grep -q 'kind = "appimage_latest"' "$root/apps/orca.toml"
grep -q 'id = "deepseek-harness-desktop"' "$root/apps/deepseek-harness-desktop.toml"
grep -q 'deepseek-ai/deepseek-harness.git' "$root/apps/deepseek-harness-desktop.toml"
grep -q 'dev:desktop' "$root/apps/deepseek-harness-desktop.toml"
grep -q 'package target' "$root/apps/deepseek-harness-desktop.toml"
grep -q 'npx --yes pnpm@11.28.5' "$root/apps/deepseek-harness-desktop.toml"
grep -q 'build:artifacts' "$root/apps/deepseek-harness-desktop.toml"
grep -q 'start:desktop' "$root/apps/deepseek-harness-desktop.toml"
grep -q 'verify_command' "$root/apps/deepseek-harness-desktop.toml"
grep -q 'both Hermes Agent' "$root/apps/orca.toml"
grep -q 'latest: true' "$root/src/commands/wizard.rs"
grep -q 'appimage_latest' "$root/docs/app-catalog.md"
grep -q 'upstream_installer' "$root/docs/app-catalog.md"
grep -q 'agent-integrations.sh' "$root/.github/workflows/ci.yml"
grep -q 'id = "firefox-nightly"' "$root/apps/firefox-nightly.toml"
grep -q 'kind = "apt"' "$root/apps/firefox-nightly.toml"
grep -q 'firefox-nightly' "$root/apps/firefox-nightly.toml"
grep -q 'packages.mozilla.org/apt' "$root/apps/firefox-nightly.toml"
grep -q '35BAA0B33E9EB396F59CA838C0BA5CE6DC6315A3' "$root/apps/firefox-nightly.toml"
grep -q 'apt_key_url' "$root/apps/firefox-nightly.toml"
grep -q 'apt_key_fingerprint' "$root/src/apps.rs"
grep -q 'fingerprint mismatch' "$root/src/apps.rs"
grep -q 'ca-certificates", "curl' "$root/src/apps.rs"
grep -q 'mktemp' "$root/src/apps.rs"
grep -q 'inspecting APT signing key' "$root/src/apps.rs"
grep -q 'firefox-nightly.asc' "$root/apps/firefox-nightly.toml"
grep -q 'Firefox Nightly' "$root/README.md"
grep -q 'firefox-nightly' "$root/docs/app-catalog.md"
printf '%s\n' 'App integration contracts passed'

check_file neohtop
grep -q 'id = "neohtop"' "$root/apps/neohtop.toml"
grep -q 'kind = "source"' "$root/apps/neohtop.toml"
grep -q 'Abdenasser/neohtop.git' "$root/apps/neohtop.toml"
grep -q 'npm ci' "$root/apps/neohtop.toml"
grep -q 'npm run check' "$root/apps/neohtop.toml"
grep -q 'npm run tauri build' "$root/apps/neohtop.toml"
grep -q 'libwebkit2gtk-4.1-dev' "$root/apps/neohtop.toml"
grep -q 'libayatana-appindicator3-dev' "$root/apps/neohtop.toml"
grep -qi 'neohtop' "$root/docs/app-catalog.md"

grep -Fq 'String.fromCharCode(46)' "$root/apps/neohtop.toml"
grep -Fq 'Node.js 22 or newer' "$root/apps/neohtop.toml"
