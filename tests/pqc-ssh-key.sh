#!/bin/sh
set -eu

fail() {
  printf 'PQC/SSH regression: %s\n' "$*" >&2
  exit 1
}

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
script="$root/scripts/riceshower-security-pqc"
test -f "$script" || fail "security script is missing"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
mkdir -p "$tmp/bin" "$tmp/home/.ssh"
export HOME="$tmp/home"
export RICESHOWER_TEST_NONINTERACTIVE=1
export PATH="$tmp/bin:$PATH"
export FAKE_CALLS="$tmp/calls"
: > "$FAKE_CALLS"

cat > "$tmp/bin/ssh-keygen" <<'STUB'
#!/bin/sh
set -eu
printf 'ssh-keygen %s\n' "$*" >> "$FAKE_CALLS"
while [ "$#" -gt 0 ]; do
  if [ "$1" = "-f" ]; then
    shift
    key="$1"
    umask 077
    printf '%s\n' 'PRIVATE-KEY-MATERIAL' > "$key"
    printf '%s\n' 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFakeRiceShowerKey riceshower' > "$key.pub"
    chmod 600 "$key"
    chmod 644 "$key.pub"
    exit 0
  fi
  shift
done
exit 2
STUB

cat > "$tmp/bin/gh" <<'STUB'
#!/bin/sh
printf 'gh must never be invoked by local key setup: %s\n' "$*" >> "$FAKE_CALLS"
exit 99
STUB
chmod +x "$tmp/bin/ssh-keygen" "$tmp/bin/gh"

output=$(bash "$script" ssh-key)
key="$HOME/.ssh/id_ed25519_riceshower"
test -s "$key" || fail "private key was not generated"
test -s "$key.pub" || fail "public key was not generated"
test "$(stat -c '%a' "$key")" = 600 || fail "private key permissions must be 600"
test "$(stat -c '%a' "$key.pub")" = 644 || fail "public key permissions must be 644"
printf '%s\n' "$output" | grep -Fq 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFakeRiceShowerKey riceshower' || fail "public key must be printed for manual GitHub registration"
printf '%s\n' "$output" | grep -Fq 'https://github.com/settings/keys' || fail "manual GitHub registration URL must be shown"
grep -Fxq 'Host github.com' "$HOME/.ssh/config" || fail "GitHub SSH host configuration was not created"
grep -Fxq '    IdentityFile ~/.ssh/id_ed25519_riceshower' "$HOME/.ssh/config" || fail "GitHub SSH config does not select the RiceShower key"
if grep -Fq 'gh ' "$FAKE_CALLS"; then
  fail "local SSH key setup must not invoke GitHub CLI or upload the key"
fi

before=$(grep -c 'ssh-keygen ' "$FAKE_CALLS")
bash "$script" ssh-key >/dev/null
after=$(grep -c 'ssh-keygen ' "$FAKE_CALLS")
test "$before" = "$after" || fail "existing private key must never be overwritten"
test "$(grep -c '^Host github.com$' "$HOME/.ssh/config")" -eq 1 || fail "SSH config must not gain duplicate GitHub host blocks"
if bash "$script" ssh-key --github >/dev/null 2>&1; then
  fail "automatic GitHub registration option must not be accepted"
fi
if grep -Fq 'PRIVATE-KEY-MATERIAL' "$HOME/.ssh/config" "$key.pub"; then
  fail "private key material must never be exposed in public files"
fi

orphan_home="$tmp/orphan-home"
mkdir -p "$orphan_home/.ssh"
cat > "$orphan_home/.ssh/id_ed25519_riceshower.pub" <<'KEY'
ssh-ed25519 AAAAexisting-orphan-key keep-me
KEY
export HOME="$orphan_home"
orphan_error=$(bash "$script" ssh-key 2>&1) && fail "orphaned public key must be preserved and reported, not overwritten"
printf '%s\n' "$orphan_error" | grep -Fq "Refusing to generate a private key while existing key material is present" || fail "orphaned-key refusal message is missing"
if printf '%s\n' "$orphan_error" | grep -Fq '\n'; then
  fail "orphaned-key refusal message contains a literal escaped newline"
fi
test "$(cat "$HOME/.ssh/id_ed25519_riceshower.pub")" = 'ssh-ed25519 AAAAexisting-orphan-key keep-me' || fail "orphaned public key was modified"
if [ -e "$HOME/.ssh/id_ed25519_riceshower" ]; then
  fail "a private key must not be generated over an orphaned public key"
fi

status_output=$(bash "$script" status)
printf '%s\n' "$status_output" | grep -Fq "local capability is not proof" || fail "PQC status must distinguish local support from negotiated PQC"

printf '%s\n' "PQC SSH key generation and manual GitHub registration checks passed"

noninteractive_home="$tmp/noninteractive-home"
mkdir -p "$noninteractive_home/.ssh"
export HOME="$noninteractive_home"
unset RICESHOWER_TEST_NONINTERACTIVE
noninteractive_output=$(bash "$script" ssh-key </dev/null 2>&1) || fail "non-interactive key setup should exit safely without hanging"
printf '%s\n' "$noninteractive_output" | grep -Fq "requires an interactive terminal" || fail "non-interactive TTY guard message is missing"

export RICESHOWER_TEST_NONINTERACTIVE=1
export HOME="$tmp/timeout-home"
mkdir -p "$HOME/.ssh"
cat > "$tmp/bin/timeout" <<'STUB'
#!/bin/sh
set -eu
[ "$1" = "--foreground" ] || exit 90
[ "$2" = "-k" ] || exit 92
[ "$3" = "5" ] || exit 93
[ "$4" = "90" ] || exit 91
shift 4
exec "$@"
STUB
chmod +x "$tmp/bin/timeout"
bash "$script" ssh-key >/dev/null 2>&1 || fail "bounded ssh-keygen path should complete with the test stub"
grep -Fq 'ssh-keygen -t ed25519 -f' "$FAKE_CALLS" || fail "Ed25519 generation must use the bounded helper"
if grep -Fq -- '-a 64' "$FAKE_CALLS"; then
  fail "key generation must use the OpenSSH default KDF rounds rather than forcing 64"
fi

printf '%s\n' "PQC SSH non-interactive guard and bounded key-generation checks passed"
