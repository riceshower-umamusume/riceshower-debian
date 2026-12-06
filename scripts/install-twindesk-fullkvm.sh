#!/usr/bin/env bash
set -Eeuo pipefail

REF="${TWINDESK_REF:-main}"
DRY_RUN=0
for arg in "$@"; do
  case "$arg" in
    --dry-run) DRY_RUN=1 ;;
    --help|-h)
      cat <<'USAGE'
Usage: bash scripts/install-twindesk-fullkvm.sh [--dry-run]

Builds the upstream InukaAsith/TwinDesk Full KVM edition from source and
installs its generated x86_64 Debian package. Set TWINDESK_REF to select an
upstream branch, tag, or commit (default: main).

The Full KVM service is NOT enabled automatically. Open TwinDesk → Full KVM
and explicitly approve its privileged service setup there.
USAGE
      exit 0
      ;;
    *) echo "Unknown argument: $arg" >&2; exit 2 ;;
  esac
done

say() { printf '[TwinDesk Full KVM] %s\n' "$*"; }
run() {
  printf '+'
  printf ' %q' "$@"
  printf '\n'
  if [ "$DRY_RUN" -eq 0 ]; then "$@"; fi
}

if [ "$DRY_RUN" -eq 1 ]; then
  say "dry-run: would install Node.js/npm and native build dependencies with APT"
  say "dry-run: would clone https://github.com/InukaAsith/TwinDesk at ref $REF"
  say "dry-run: would run npm ci, build Linux helpers, then TWINDESK_EDITION=full-kvm npm run dist"
  say "dry-run: would install the generated TwinDesk-FullKVM-*.deb with APT"
  say "dry-run: would leave the privileged Full KVM service disabled until the user enables it in the app"
  exit 0
fi

[ -r /etc/os-release ] || { say "Debian host not detected"; exit 1; }
. /etc/os-release
case "${ID:-}" in debian) ;; *) say "only Debian is supported (detected: ${ID:-unknown})"; exit 1 ;; esac
case "$(dpkg --print-architecture)" in
  amd64) ;;
  *) say "upstream Linux packaging currently targets x86_64/amd64 only"; exit 1 ;;
esac
command -v git >/dev/null || { say "git is required"; exit 1; }
command -v sudo >/dev/null || [ "$(id -u)" -eq 0 ] || { say "sudo is required"; exit 1; }

SUDO=()
if [ "$(id -u)" -ne 0 ]; then SUDO=(sudo); fi

run "${SUDO[@]}" apt-get update
run "${SUDO[@]}" apt-get install -y --no-install-recommends \
  build-essential ca-certificates curl git pkg-config nodejs npm \
  libx11-dev libxi-dev libxtst-dev libxext-dev libxrandr-dev \
  libxfixes-dev libglib2.0-dev libpam0g-dev

NODE_MAJOR="$(node -p 'Number(process.versions.node.split(".")[0])')"
if [ "$NODE_MAJOR" -lt 18 ]; then
  say "Node.js 18 or newer is required by upstream TwinDesk (found: $(node --version))"
  exit 1
fi

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/riceshower-twindesk-fullkvm.XXXXXX")"
cleanup() { rm -rf -- "$WORK_DIR"; }
trap cleanup EXIT

run git clone --filter=blob:none --depth=1 https://github.com/InukaAsith/TwinDesk.git "$WORK_DIR/TwinDesk"
if [ "$REF" != main ]; then
  run git -C "$WORK_DIR/TwinDesk" fetch --depth=1 origin "$REF"
  run git -C "$WORK_DIR/TwinDesk" checkout --detach FETCH_HEAD
fi

UPSTREAM_COMMIT="$(git -C "$WORK_DIR/TwinDesk" rev-parse HEAD)"
say "Building upstream commit $UPSTREAM_COMMIT"
run npm --prefix "$WORK_DIR/TwinDesk/linux" ci --no-audit --no-fund
(
  cd "$WORK_DIR/TwinDesk/linux"
  say "Building Full KVM edition (not the normal edition)"
  TWINDESK_EDITION=full-kvm npm run dist
)

PACKAGE="$(find "$WORK_DIR/TwinDesk/linux/dist" -maxdepth 1 -type f -name 'TwinDesk-FullKVM-*.deb' -print -quit)"
[ -n "$PACKAGE" ] || { say "upstream build did not produce TwinDesk-FullKVM-*.deb"; exit 1; }
DEB_NAME="$(dpkg-deb --field "$PACKAGE" Package)"
[ -n "$DEB_NAME" ] || { say "could not read Debian package metadata"; exit 1; }
say "Installing $PACKAGE ($DEB_NAME)"
run "${SUDO[@]}" apt-get install -y "$PACKAGE"
dpkg-query -W -f='${Status} ${Version}\n' "$DEB_NAME" | grep -q '^install ok installed ' || {
  say "package installation verification failed"
  exit 1
}
say "TwinDesk Full KVM edition installed."
say "The privileged Full KVM service remains off until explicitly enabled in TwinDesk → Full KVM."
