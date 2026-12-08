#!/bin/sh
set -eu

ROOT="$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
BIN="$TMP/bin"
STATE="$TMP/state"
UNITS="$TMP/units"
INSTALL_BIN="$TMP/install"
mkdir -p "$BIN" "$STATE" "$UNITS" "$INSTALL_BIN"
export PATH="$BIN:$PATH"
export RICESHOWER_DNS_EGRESS_STATE_DIR="$STATE"
export RICESHOWER_DNS_EGRESS_UNIT_DIR="$UNITS"
export RICESHOWER_DNS_EGRESS_BIN_DIR="$INSTALL_BIN"
export RICESHOWER_DNS_EGRESS_TEST_MODE=1
export RICESHOWER_DNS_EGRESS_NFT_BIN="$BIN/nft"
export RICESHOWER_DNS_EGRESS_RESOLVECTL_BIN="$BIN/resolvectl"
export RICESHOWER_DNS_EGRESS_SYSTEMCTL_BIN="$BIN/systemctl"
export NFT_LOG="$TMP/nft.log"
export RESOLVECTL_MODE="$TMP/resolvectl-mode"
export NFT_PRESENT="$TMP/nft-present"
export NFT_FAIL="$TMP/nft-fail"
export NFT_DELETE_FAIL="$TMP/nft-delete-fail"
SCRIPT="$ROOT/scripts/riceshower-dns-egress"

cat > "$BIN/nft" <<'MOCK'
#!/bin/sh
printf '%s\n' "$*" >> "$NFT_LOG"
case "$1" in
  list)
    [ -f "$NFT_PRESENT" ] || exit 1
    exit 0
    ;;
  -f)
    [ ! -f "$NFT_FAIL" ] || exit 1
    cat "$2" >> "$NFT_LOG"
    : > "$NFT_PRESENT"
    exit 0
    ;;
  delete)
    [ ! -f "$NFT_DELETE_FAIL" ] || exit 1
    rm -f "$NFT_PRESENT"
    exit 0
    ;;
  *) exit 2 ;;
esac
MOCK

cat > "$BIN/resolvectl" <<'MOCK'
#!/bin/sh
case "$1" in
  dns)
    case "$(cat "$RESOLVECTL_MODE")" in
      clean) printf 'Global: 127.0.2.10\nLink 2 (eth0):\n' ;;
      dhcp|vpn) printf 'Global: 127.0.2.10\nLink 2 (eth0): 192.168.1.1\n' ;;
      *) exit 2 ;;
    esac
    ;;
  domain)
    case "$(cat "$RESOLVECTL_MODE")" in
      split) printf 'Global: ~.\nLink 9 (wg0): ~corp.example\n' ;;
      clean|dhcp|vpn) printf 'Global: ~.\nLink 2 (eth0):\n' ;;
      *) exit 2 ;;
    esac
    ;;
  *) exit 2 ;;
esac
MOCK

cat > "$BIN/systemctl" <<'MOCK'
#!/bin/sh
printf '%s\n' "$*" >> "$TMP_SYSTEMCTL_LOG"
case "$1" in
  is-active) exit 0 ;;
  daemon-reload|enable|disable) exit 0 ;;
  *) exit 2 ;;
esac
MOCK
export TMP_SYSTEMCTL_LOG="$TMP/systemctl.log"
chmod +x "$BIN/nft" "$BIN/resolvectl" "$BIN/systemctl"
: > "$NFT_LOG"
printf 'clean\n' > "$RESOLVECTL_MODE"

fail() { echo "FAIL: $*" >&2; exit 1; }
assert_contains() { grep -Fq -- "$2" "$1" || fail "expected '$2' in $1"; }
assert_not_contains() { ! grep -Fq -- "$2" "$1" || fail "did not expect '$2' in $1"; }

cat > "$UNITS/riceshower-dns-egress-guard.service" <<'UNIT'
# User-owned systemd service that happens to use RiceShower's unit name.
[Unit]
Description=Do not overwrite this user service
UNIT
cat > "$UNITS/riceshower-dns-egress-guard.timer" <<'UNIT'
# User-owned systemd timer that happens to use RiceShower's unit name.
[Unit]
Description=Do not overwrite this user timer
UNIT
if sh "$SCRIPT" enable 2>/dev/null; then
  fail "enable must refuse to overwrite pre-existing unowned systemd units"
fi
grep -Fq 'Do not overwrite this user service' "$UNITS/riceshower-dns-egress-guard.service" ||
  fail "pre-existing user service was modified"
grep -Fq 'Do not overwrite this user timer' "$UNITS/riceshower-dns-egress-guard.timer" ||
  fail "pre-existing user timer was modified"
[ ! -f "$STATE/enabled" ] || fail "refused enable must not persist strict DNS state"
[ ! -f "$NFT_PRESENT" ] || fail "refused enable must not install firewall rules"
rm -f "$UNITS/riceshower-dns-egress-guard.service" "$UNITS/riceshower-dns-egress-guard.timer"

sh "$SCRIPT" enable
[ -f "$STATE/enabled" ] || fail "enable must persist opt-in state"
[ -f "$UNITS/riceshower-dns-egress-guard.timer" ] || fail "enable must install a guard timer"
assert_contains "$NFT_LOG" 'table inet riceshower_dns_egress'
assert_contains "$NFT_LOG" 'meta l4proto { tcp, udp } th dport { 53, 853 }'
assert_contains "$NFT_LOG" 'oifname "lo" accept'

sh "$SCRIPT" disable
: > "$NFT_LOG"
printf 'dhcp\n' > "$RESOLVECTL_MODE"
if sh "$SCRIPT" enable 2>/dev/null; then fail "must reject DHCP per-link DNS"; fi
assert_not_contains "$NFT_LOG" '-f '
[ ! -f "$STATE/enabled" ] || fail "rejected enable must not persist state"

printf 'clean\n' > "$RESOLVECTL_MODE"
sh "$SCRIPT" enable
printf 'split\n' > "$RESOLVECTL_MODE"
if sh "$SCRIPT" guard 2>/dev/null; then fail "guard must report split DNS rollback"; fi
[ ! -f "$STATE/enabled" ] || fail "split DNS guard must clear opt-in state"
[ ! -f "$NFT_PRESENT" ] || fail "split DNS guard must remove only RiceShower nft table"
assert_contains "$NFT_LOG" 'delete table inet riceshower_dns_egress'

printf 'clean\n' > "$RESOLVECTL_MODE"
sh "$SCRIPT" enable
printf 'vpn\n' > "$RESOLVECTL_MODE"
if sh "$SCRIPT" guard 2>/dev/null; then fail "guard must rollback on VPN DNS"; fi
[ ! -f "$NFT_PRESENT" ] || fail "VPN guard must remove egress table"

printf 'clean\n' > "$RESOLVECTL_MODE"
sh "$SCRIPT" enable
printf 'unknown\n' > "$RESOLVECTL_MODE"
if sh "$SCRIPT" guard 2>/dev/null; then fail "guard must rollback when resolver topology is unavailable"; fi
[ ! -f "$STATE/enabled" ] || fail "unknown resolver topology must clear opt-in state"
[ ! -f "$NFT_PRESENT" ] || fail "unknown resolver topology must remove the firewall table"

: > "$NFT_PRESENT"
printf 'clean\n' > "$RESOLVECTL_MODE"
if sh "$SCRIPT" enable 2>/dev/null; then fail "must refuse pre-existing table"; fi
[ -f "$NFT_PRESENT" ] || fail "must preserve pre-existing nft table"
rm -f "$NFT_PRESENT"

: > "$NFT_FAIL"
if sh "$SCRIPT" enable 2>/dev/null; then fail "must surface nft apply failure"; fi
[ ! -f "$STATE/enabled" ] || fail "failed nft apply must not persist state"
[ ! -e "$INSTALL_BIN/riceshower-dns-egress" ] || fail "failed nft apply must remove the newly installed helper"
rm -f "$NFT_FAIL"

printf 'clean\n' > "$RESOLVECTL_MODE"
sh "$SCRIPT" enable
sh "$SCRIPT" disable
sh "$SCRIPT" disable
[ ! -f "$STATE/enabled" ] || fail "disable must clear state"
[ ! -f "$NFT_PRESENT" ] || fail "disable must remove feature table"
[ ! -f "$UNITS/riceshower-dns-egress-guard.timer" ] || fail "disable must remove guard timer"

echo "Strict DNS egress integration tests passed"
