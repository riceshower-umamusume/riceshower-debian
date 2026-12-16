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
check_build_storage() {
  local path="$1" required_gib="$2" minimum_kib available_kib available_inodes
  minimum_kib=$((required_gib * 1024 * 1024))
  mkdir -p "$path"
  available_kib="$(df -Pk "$path" | awk 'END {print $4}')"
  case "$available_kib" in
    ''|*[!0-9]*) say "could not determine free space for $path"; return 1 ;;
  esac
  if [ "$available_kib" -lt "$minimum_kib" ]; then
    say "build requires ${required_gib} GiB free; found $((available_kib / 1024)) MiB on $path"
    return 1
  fi
  available_inodes="$(df -Pi "$path" | awk 'END {print $4}')"
  case "$available_inodes" in
    -) ;;
    ''|*[!0-9]*) say "could not determine free inodes for $path"; return 1 ;;
    *)
      if [ "$available_inodes" -lt 20000 ]; then
        say "build requires at least 20000 free inodes; found $available_inodes on $path"
        return 1
      fi
      ;;
  esac
}
run() {
  printf '+'
  printf ' %q' "$@"
  printf '\n'
  if [ "$DRY_RUN" -eq 0 ]; then "$@"; fi
}

if [ "$DRY_RUN" -eq 1 ]; then
  say "dry-run: would install native build dependencies with APT"
  say "dry-run: would use Node.js >= 22.12 with bundled npm, downloading a checksum-verified Node.js 24 binary if needed"
  say "dry-run: would clone https://github.com/InukaAsith/TwinDesk at ref $REF"
  say "dry-run: would validate the pinned git dependency allowlist, then run npm ci --allow-git=all, build Linux helpers, and TWINDESK_EDITION=full-kvm npm run dist"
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
BUILD_TMP="$HOME/.cache/noctalia-setup/tmp/twindesk-fullkvm"
mkdir -p "$BUILD_TMP"
export TMPDIR="$BUILD_TMP" TMP="$BUILD_TMP" TEMP="$BUILD_TMP"
check_build_storage "$BUILD_TMP" 6 || exit 1
run "${SUDO[@]}" apt-get install -y --no-install-recommends \
  build-essential ca-certificates curl git pkg-config \
  libx11-dev libxi-dev libxtst-dev libxext-dev libxrandr-dev \
  libxfixes-dev libglib2.0-dev

check_build_storage "$BUILD_TMP" 6 || exit 1
WORK_DIR="$(mktemp -d "$BUILD_TMP/riceshower-twindesk-fullkvm.XXXXXX")"
cleanup() { rm -rf -- "$WORK_DIR"; }
trap cleanup EXIT

node_version_ok() {
  command -v node >/dev/null 2>&1 || return 1
  command -v npm >/dev/null 2>&1 || return 1
  node -e '
    const [major, minor] = process.versions.node.split(".").map(Number);
    process.exit(major > 22 || (major === 22 && minor >= 12) || major >= 24 ? 0 : 1);
  '
}

if ! node_version_ok; then
  say "installing a temporary, checksum-verified Node.js 24 runtime with bundled npm"
  NODE_DIST="https://nodejs.org/dist/latest-v24.x"
  run curl -fsS "$NODE_DIST/SHASUMS256.txt" -o "$WORK_DIR/SHASUMS256.txt"
  NODE_ARCHIVE="$(awk '$2 ~ /^node-v.*-linux-x64\.tar\.xz$/ { print $2; exit }' "$WORK_DIR/SHASUMS256.txt")"
  [ -n "$NODE_ARCHIVE" ] || { say "could not find the Node.js 24 linux-x64 archive"; exit 1; }
  run curl -fsS "$NODE_DIST/$NODE_ARCHIVE" -o "$WORK_DIR/$NODE_ARCHIVE"
  (cd "$WORK_DIR" && grep -E "^[0-9a-f]{64}  ${NODE_ARCHIVE}$" SHASUMS256.txt | sha256sum -c -)
  run tar -xJf "$WORK_DIR/$NODE_ARCHIVE" -C "$WORK_DIR"
  NODE_BIN="$WORK_DIR/${NODE_ARCHIVE%.tar.xz}/bin"
  export PATH="$NODE_BIN:$PATH"
fi

node_version_ok || {
  say "Node.js 22.12 or newer is required by upstream Electron (found: $(node --version 2>/dev/null || echo unavailable))"
  exit 1
}
say "using Node.js $(node --version) and npm $(npm --version)"

if ! [ -r /usr/include/security/pam_modules.h ]; then
  say "PAM development headers are unavailable; upstream will omit the optional biometric PAM module"
fi

run git clone --filter=blob:none --depth=1 https://github.com/InukaAsith/TwinDesk.git "$WORK_DIR/TwinDesk"
if [ "$REF" != main ]; then
  run git -C "$WORK_DIR/TwinDesk" fetch --depth=1 origin "$REF"
  run git -C "$WORK_DIR/TwinDesk" checkout --detach FETCH_HEAD
fi

UPSTREAM_COMMIT="$(git -C "$WORK_DIR/TwinDesk" rev-parse HEAD)"
say "Building upstream commit $UPSTREAM_COMMIT"

validate_git_dependencies() {
  node - "$WORK_DIR/TwinDesk/linux/package-lock.json" <<'NODE'
const fs = require("node:fs");
const lock = JSON.parse(fs.readFileSync(process.argv[2], "utf8"));
const allowed = new Set([
  "git+ssh://git@github.com/electron/node-gyp.git#06b29aafb7708acef8b3669835c8a7857ebc92d2",
]);
const gitEntries = Object.entries(lock.packages || {}).filter(([, entry]) =>
  typeof entry.resolved === "string" &&
  /^(git\+|github:)/.test(entry.resolved)
);
const unexpected = gitEntries.filter(([, entry]) => !allowed.has(entry.resolved));
if (unexpected.length || gitEntries.length !== allowed.size ||
    [...allowed].some(url => !gitEntries.some(([, entry]) => entry.resolved === url))) {
  console.error("Unexpected TwinDesk git dependency set; refusing npm git access.");
  for (const [name, entry] of gitEntries) {
    console.error(`  ${name}: ${entry.resolved}`);
  }
  process.exit(1);
}
console.log("Validated pinned git dependency: @electron/node-gyp");
NODE
}
validate_git_dependencies
NPM_CACHE="$(npm config get cache)"
check_build_storage "$NPM_CACHE" 6 || exit 1
run npm ci --allow-git=all --prefix "$WORK_DIR/TwinDesk/linux" --no-audit --no-fund
check_build_storage "$BUILD_TMP" 6 || exit 1
check_build_storage "$NPM_CACHE" 6 || exit 1
(
  cd "$WORK_DIR/TwinDesk/linux"
  say "Building Full KVM edition (not the normal edition)"
  CMAKE_BUILD_PARALLEL_LEVEL=8 MAKEFLAGS=-j8 TWINDESK_EDITION=full-kvm npm run dist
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
