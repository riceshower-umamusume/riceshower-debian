#!/bin/sh
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
helper="$root/scripts/ensure-build-deps.sh"
bash_path=$(command -v bash)
[ -f "$helper" ] || {
    printf 'missing minimal-system build dependency bootstrap: %s\n' "$helper" >&2
    exit 1
}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
mkdir -p "$tmp/missing" "$tmp/ready"

cat > "$tmp/missing/sudo" <<'MOCK'
#!/bin/sh
set -eu
[ "$1" = apt-get ] || exit 2
shift
exec "$MOCK_TOOL_BIN/apt-get" "$@"
MOCK
cat > "$tmp/missing/apt-get" <<'MOCK'
#!/bin/sh
set -eu
printf '%s\n' "$*" >> "$APT_LOG"
if [ "${1:-}" = install ]; then
    for tool in cc ld; do
        printf '#!/bin/sh\nexit 0\n' > "$MOCK_TOOL_BIN/$tool"
        /usr/bin/chmod +x "$MOCK_TOOL_BIN/$tool"
    done
    printf '#!/bin/sh\n[ "${1:-}" = --exists ]\n' > "$MOCK_TOOL_BIN/pkg-config"
    /usr/bin/chmod +x "$MOCK_TOOL_BIN/pkg-config"
fi
MOCK
chmod +x "$tmp/missing/sudo" "$tmp/missing/apt-get"

export APT_LOG="$tmp/apt.log"
export MOCK_TOOL_BIN="$tmp/missing"
: > "$APT_LOG"
PATH="$tmp/missing" "$bash_path" "$helper"
grep -Eq '(^| )install( |$)' "$APT_LOG" || {
    printf 'missing toolchain did not trigger APT installation\n' >&2
    exit 1
}
grep -Fq 'build-essential' "$APT_LOG"
grep -Fq 'binutils' "$APT_LOG"
grep -Fq 'pkg-config' "$APT_LOG"
first_install_count=$(wc -l < "$APT_LOG")
PATH="$tmp/missing" "$bash_path" "$helper"
[ "$(wc -l < "$APT_LOG")" -eq "$first_install_count" ] || {
    printf 'toolchain bootstrap should be idempotent after installation\n' >&2
    exit 1
}

cat > "$tmp/ready/cc" <<'MOCK'
#!/bin/sh
exit 0
MOCK
cat > "$tmp/ready/ld" <<'MOCK'
#!/bin/sh
exit 0
MOCK
cat > "$tmp/ready/pkg-config" <<'MOCK'
#!/bin/sh
[ "${1:-}" = --exists ]
MOCK
chmod +x "$tmp/ready/cc" "$tmp/ready/ld" "$tmp/ready/pkg-config"
: > "$APT_LOG"
PATH="$tmp/ready" "$bash_path" "$helper"
[ ! -s "$APT_LOG" ] || {
    printf 'complete toolchain should not trigger APT installation\n' >&2
    exit 1
}

printf 'minimal Debian build dependency bootstrap checks passed\n'
