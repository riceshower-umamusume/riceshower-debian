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
export FAKE_GH_KEYS="$tmp/gh-keys"
export FAKE_GH_CALLS="$tmp/gh-calls"
: > "$FAKE_GH_KEYS"
: > "$FAKE_GH_CALLS"

cat > "$tmp/bin/ssh-keygen" <<'STUB'
#!/bin/sh
set -eu
printf 'ssh-keygen %s\n' "$*" >> "$FAKE_GH_CALLS"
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
set -eu
printf 'gh %s\n' "$*" >> "$FAKE_GH_CALLS"
case "$1 $2" in
  "auth status")
    exit 0
    ;;
  "api user/keys")
    cat "$FAKE_GH_KEYS"
    exit 0
    ;;
  "ssh-key add")
    pub=''
    while [ "$#" -gt 0 ]; do
      case "$1" in
        *.pub) pub="$1" ;;
      esac
      shift
    done
    test -n "$pub"
    grep -Fx "$(cat "$pub")" "$FAKE_GH_KEYS" >/dev/null 2>&1 || cat "$pub" >> "$FAKE_GH_KEYS"
    exit 0
    ;;
esac
exit 2
STUB

chmod +x "$tmp/bin/ssh-keygen" "$tmp/bin/gh"

bash "$script" ssh-key --github
key="$HOME/.ssh/id_ed25519_riceshower"
test -s "$key" || fail "private key was not generated"
test -s "$key.pub" || fail "public key was not generated"
test "$(stat -c '%a' "$key")" = 600 || fail "private key permissions must be 600"
test "$(stat -c '%a' "$key.pub")" = 644 || fail "public key permissions must be 644"
grep -Fq 'gh ssh-key add' "$FAKE_GH_CALLS" || fail "public key was not registered with GitHub"
grep -Fxq 'Host github.com' "$HOME/.ssh/config" || fail "GitHub SSH host configuration was not created"
grep -Fxq '    IdentityFile ~/.ssh/id_ed25519_riceshower' "$HOME/.ssh/config" || fail "GitHub SSH config does not select the RiceShower key"

before=$(grep -c 'ssh-keygen ' "$FAKE_GH_CALLS")
bash "$script" ssh-key --github
after=$(grep -c 'ssh-keygen ' "$FAKE_GH_CALLS")
test "$before" = "$after" || fail "existing private key must never be overwritten"
test "$(wc -l < "$FAKE_GH_KEYS")" -eq 1 || fail "GitHub public key registration must be idempotent"
test "$(grep -c '^Host github.comif grep -Fq 'PRIVATE-KEY-MATERIAL' "$FAKE_GH_KEYS"; then
  fail "private key material must never be uploaded"
fi

printf '%s\n' "PQC SSH key generation and GitHub registration checks passed"
 "$HOME/.ssh/config")" -eq 1 || fail "SSH config must not gain duplicate GitHub host blocks"
if grep -Fq 'PRIVATE-KEY-MATERIAL' "$FAKE_GH_KEYS"; then
  fail "private key material must never be uploaded"
fi

printf '%s\n' "PQC SSH key generation and GitHub registration checks passed"
