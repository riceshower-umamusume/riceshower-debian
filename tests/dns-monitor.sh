#!/bin/sh
set -eu

ROOT="$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT HUP INT TERM

BIN="$TMP/bin"
RUN="$TMP/run"
mkdir -p "$BIN" "$RUN"
export RICESHOWER_DNS_RUN_DIR="$RUN"
export RICESHOWER_DNS_DIG_BIN="$BIN/dig"
export DNSMASQ_INACTIVE_FILE="$TMP/dnsmasq-inactive"
export DNSMASQ_ACTIVATING_FILE="$TMP/dnsmasq-activating"
export FAIL_PRIMARY_FILE="$TMP/fail-primary"
export FAIL_SECONDARY_FILE="$TMP/fail-secondary"
export FAIL_RESTART_FILE="$TMP/fail-restart"
export FAIL_MV_FILE="$TMP/fail-mv"
export FAIL_STATE_MV_FILE="$TMP/fail-state-mv"
export EMPTY_PRIMARY_FILE="$TMP/empty-primary"
export SYSTEMCTL_LOG="$TMP/systemctl.log"
export DIG_LOG="$TMP/dig.log"
export PATH="$BIN:$PATH"
MONITOR="$TMP/riceshower-dns-monitor"
cp "$ROOT/scripts/riceshower-dns-monitor" "$MONITOR"
chmod +x "$MONITOR"

cat > "$BIN/dig" <<'MOCK'
#!/bin/sh
server=""
for arg do
    case "$arg" in @*) server="$arg" ;; esac
done
printf '%s\n' "$*" >> "$DIG_LOG"
case "$server" in
    @127.0.2.2)
        [ ! -f "$FAIL_PRIMARY_FILE" ] || exit 1
        if [ -f "$EMPTY_PRIMARY_FILE" ]; then
            exit 0
        fi
        ;;
    @127.0.2.3) [ ! -f "$FAIL_SECONDARY_FILE" ] || exit 1 ;;
    *) exit 2 ;;
esac
case "$*" in
    *" AAAA") printf '2606:2800:220:1:248:1893:25c8:1946\n' ;;
    *) printf '93.184.216.34\n' ;;
esac
MOCK

cat > "$BIN/systemctl" <<'MOCK'
#!/bin/sh
case "$1" in
    show)
        if [ -f "$DNSMASQ_ACTIVATING_FILE" ]; then
            printf 'activating\n'
        elif [ -f "$DNSMASQ_INACTIVE_FILE" ]; then
            printf 'inactive\n'
        else
            printf 'active\n'
        fi
        ;;
    restart)
        [ "${2:-}" = "--no-block" ] || {
            echo "blocking restart is forbidden in the DNS monitor" >&2
            exit 90
        }
        printf '%s\n' "$*" >> "$SYSTEMCTL_LOG"
        [ ! -f "$FAIL_RESTART_FILE" ]
        ;;
    *) exit 2 ;;
esac
MOCK

cat > "$BIN/resolvectl" <<'MOCK'
#!/bin/sh
exit 0
MOCK

cat > "$BIN/mv" <<'MOCK'
#!/bin/sh
[ ! -f "$FAIL_MV_FILE" ] || exit 91
if [ -f "$FAIL_STATE_MV_FILE" ]; then
    for arg do
        case "$arg" in *riceshower-dns-state.*) exit 92 ;; esac
    done
fi
exec /usr/bin/mv "$@"
MOCK
chmod +x "$BIN/dig" "$BIN/systemctl" "$BIN/resolvectl" "$BIN/mv"

assert_eq() {
    expected="$1"
    actual="$2"
    message="$3"
    if [ "$expected" != "$actual" ]; then
        echo "FAIL: $message (expected '$expected', got '$actual')" >&2
        exit 1
    fi
}
state_upstream() {
    sed -n 's/^upstream=//p' "$RUN/riceshower-dns-monitor.state"
}
state_successes() {
    sed -n 's/^primary_successes=//p' "$RUN/riceshower-dns-monitor.state"
}
run_monitor() {
    "$MONITOR" "$@" >/dev/null
}

run_monitor --initialize
assert_eq cloudflare "$(state_upstream)" "initialize selects healthy primary"
assert_eq 2 "$(grep -c '^server=' "$RUN/riceshower-dnsmasq-upstreams.conf")" "both healthy DoH upstreams are available for same-query failover"
assert_eq 'server=127.0.2.2#5353' "$(sed -n '1p' "$RUN/riceshower-dnsmasq-upstreams.conf")" "Cloudflare remains the preferred upstream"
assert_eq 'server=127.0.2.3#5353' "$(sed -n '2p' "$RUN/riceshower-dnsmasq-upstreams.conf")" "Quad9 is the immediate fallback"
grep -q 'example.com A' "$DIG_LOG"
grep -q 'example.com AAAA' "$DIG_LOG"

: > "$EMPTY_PRIMARY_FILE"
printf 'upstream=cloudflare\nprimary_successes=0\n' > "$RUN/riceshower-dns-monitor.state"
run_monitor
assert_eq quad9 "$(state_upstream)" "NOERROR without an answer is not a healthy upstream"
assert_eq 'server=127.0.2.3#5353' "$(cat "$RUN/riceshower-dnsmasq-upstreams.conf")" "empty-answer primary is excluded from upstream list"
rm -f "$EMPTY_PRIMARY_FILE"

: > "$FAIL_PRIMARY_FILE"
printf 'upstream=cloudflare\nprimary_successes=0\n' > "$RUN/riceshower-dns-monitor.state"
: > "$FAIL_MV_FILE"
if run_monitor; then
    echo "FAIL: monitor accepted a failed atomic upstream-file replacement" >&2
    exit 1
fi
if find "$RUN" -maxdepth 1 -name 'riceshower-dns-upstreams.*' -print -quit | grep -q .; then
    echo "FAIL: monitor left an upstream temporary file after mv failure" >&2
    exit 1
fi
rm -f "$FAIL_MV_FILE"
run_monitor
assert_eq quad9 "$(state_upstream)" "primary failure selects Quad9"
: > "$FAIL_STATE_MV_FILE"
if run_monitor; then
    echo "FAIL: monitor accepted a failed atomic state-file replacement" >&2
    exit 1
fi
if find "$RUN" -maxdepth 1 -name 'riceshower-dns-state.*' -print -quit | grep -q .; then
    echo "FAIL: monitor left a state temporary file after mv failure" >&2
    exit 1
fi
rm -f "$FAIL_STATE_MV_FILE"
assert_eq 'server=127.0.2.3#5353' "$(cat "$RUN/riceshower-dnsmasq-upstreams.conf")" "failed primary leaves healthy Quad9 as sole upstream"
grep -q '^restart --no-block riceshower-dnsmasq.service

: > "$FAIL_SECONDARY_FILE"
run_monitor
assert_eq none "$(state_upstream)" "both upstreams failing select fail-closed"
[ ! -s "$RUN/riceshower-dnsmasq-upstreams.conf" ]

rm -f "$FAIL_PRIMARY_FILE" "$FAIL_SECONDARY_FILE"
printf 'upstream=quad9\nprimary_successes=0\n' > "$RUN/riceshower-dns-monitor.state"
run_monitor
assert_eq quad9 "$(state_upstream)" "first recovery probe stays on Quad9"
assert_eq 1 "$(state_successes)" "first recovery probe increments counter"
assert_eq 2 "$(grep -c '^server=' "$RUN/riceshower-dnsmasq-upstreams.conf")" "recovered primary is retained as immediate fallback while Quad9 remains preferred"
run_monitor
assert_eq quad9 "$(state_upstream)" "second recovery probe stays on Quad9"
assert_eq 2 "$(state_successes)" "second recovery probe increments counter"
run_monitor
assert_eq cloudflare "$(state_upstream)" "third recovery probe returns to primary"

: > "$DNSMASQ_ACTIVATING_FILE"
: > "$SYSTEMCTL_LOG"
run_monitor
[ ! -s "$SYSTEMCTL_LOG" ]
rm -f "$DNSMASQ_ACTIVATING_FILE"

: > "$DNSMASQ_INACTIVE_FILE"
: > "$SYSTEMCTL_LOG"
run_monitor
grep -q '^restart --no-block riceshower-dnsmasq.service$' "$SYSTEMCTL_LOG"

rm -f "$DNSMASQ_INACTIVE_FILE"
printf 'upstream=quad9\nprimary_successes=2\n' > "$RUN/riceshower-dns-monitor.state"
: > "$FAIL_RESTART_FILE"
if run_monitor; then
    echo "FAIL: monitor accepted a rejected dnsmasq restart" >&2
    exit 1
fi
assert_eq quad9 "$(state_upstream)" "failed restart does not commit upstream state"

echo "DNS monitor integration tests passed"
 "$SYSTEMCTL_LOG"

: > "$FAIL_SECONDARY_FILE"
run_monitor
assert_eq none "$(state_upstream)" "both upstreams failing select fail-closed"
[ ! -s "$RUN/riceshower-dnsmasq-upstreams.conf" ]

rm -f "$FAIL_PRIMARY_FILE" "$FAIL_SECONDARY_FILE"
printf 'upstream=quad9\nprimary_successes=0\n' > "$RUN/riceshower-dns-monitor.state"
run_monitor
assert_eq quad9 "$(state_upstream)" "first recovery probe stays on Quad9"
assert_eq 1 "$(state_successes)" "first recovery probe increments counter"
run_monitor
assert_eq quad9 "$(state_upstream)" "second recovery probe stays on Quad9"
assert_eq 2 "$(state_successes)" "second recovery probe increments counter"
run_monitor
assert_eq cloudflare "$(state_upstream)" "third recovery probe returns to primary"

: > "$DNSMASQ_ACTIVATING_FILE"
: > "$SYSTEMCTL_LOG"
run_monitor
[ ! -s "$SYSTEMCTL_LOG" ]
rm -f "$DNSMASQ_ACTIVATING_FILE"

: > "$DNSMASQ_INACTIVE_FILE"
: > "$SYSTEMCTL_LOG"
run_monitor
grep -q '^restart --no-block riceshower-dnsmasq.service$' "$SYSTEMCTL_LOG"

rm -f "$DNSMASQ_INACTIVE_FILE"
printf 'upstream=quad9\nprimary_successes=2\n' > "$RUN/riceshower-dns-monitor.state"
: > "$FAIL_RESTART_FILE"
if run_monitor; then
    echo "FAIL: monitor accepted a rejected dnsmasq restart" >&2
    exit 1
fi
assert_eq quad9 "$(state_upstream)" "failed restart does not commit upstream state"

echo "DNS monitor integration tests passed"
