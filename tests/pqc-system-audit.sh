#!/bin/sh
set -eu
fail() { printf 'PQC system audit regression: %s\n' "$*" >&2; exit 1; }
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
script="$root/scripts/riceshower-security-pqc"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
mkdir -p "$tmp/bin" "$tmp/home"
export HOME="$tmp/home" PATH="$tmp/bin:$PATH" RICESHOWER_TEST_NONINTERACTIVE=1

cat > "$tmp/bin/openssl" <<'STUB'
#!/bin/sh
case "$1" in
  version) echo 'OpenSSL 3.5.0 test' ;;
  list)
    case "$*" in
      *kem*) echo '  ML-KEM-768 @ default' ;;
      *signature*) echo '  ML-DSA-65 @ default'; echo '  SLH-DSA-SHA2-128s @ default' ;;
    esac
    ;;
esac
STUB
cat > "$tmp/bin/ssh" <<'STUB'
#!/bin/sh
case "$*" in
  *'-Q kex'*) printf '%s\n' 'mlkem768x25519-sha256' 'curve25519-sha256' ;;
  *'-Q key'*) printf '%s\n' 'ssh-ed25519' 'ssh-mldsa44-ed25519' ;;
esac
STUB
cat > "$tmp/bin/swanctl" <<'STUB'
#!/bin/sh
case "$1" in
  --version) echo 'strongSwan swanctl 6.1.0' ;;
  --list-algs) printf '%s\n' 'key-exchange:' '  ML-KEM_768[ml]' ;;
esac
STUB
cat > "$tmp/bin/wg" <<'STUB'
#!/bin/sh
[ "$1" = show ] && [ "$2" = interfaces ] && echo wg0
STUB
cat > "$tmp/bin/lsblk" <<'STUB'
#!/bin/sh
printf '%s\n' 'crypt crypto_LUKS' 'part ext4'
STUB
cat > "$tmp/bin/ssh-keygen" <<'STUB'
#!/bin/sh
set -eu
type=
file=
while [ "$#" -gt 0 ]; do
  case "$1" in
    -t) shift; type=$1 ;;
    -f) shift; file=$1 ;;
  esac
  shift
done
[ "$type" = ssh-mldsa44-ed25519 ] || exit 3
umask 077
printf '%s\n' 'PRIVATE-KEY' > "$file"
printf '%s\n' 'ssh-mldsa44-ed25519 AAAATEST pqc-test' > "$file.pub"
chmod 600 "$file"
chmod 644 "$file.pub"
STUB
chmod +x "$tmp/bin/"*

output=$(bash "$script" status)
printf '%s\n' "$output" | grep -Fq 'SSH PQC hybrid signature: ssh-mldsa44-ed25519 available' || fail "SSH hybrid signature capability missing"
printf '%s\n' "$output" | grep -Fq 'strongSwan ML-KEM support: available' || fail "strongSwan ML-KEM support missing"
printf '%s\n' "$output" | grep -Fq 'WireGuard interfaces detected: wg0' || fail "WireGuard interface inventory missing"
printf '%s\n' "$output" | grep -Fq 'WireGuard is not post-quantum by default' || fail "WireGuard limitation missing"
printf '%s\n' "$output" | grep -Fq 'LUKS/crypt encrypted block device detected' || fail "LUKS inventory missing"
printf '%s\n' "$output" | grep -Fq 'LUKS keyslots are not PQC KEM key exchange' || fail "LUKS PQC limitation missing"

key_output=$(bash "$script" ssh-pqc-key)
key="$HOME/.ssh/id_mldsa44_ed25519_riceshower"
test -s "$key" || fail "PQC SSH private key missing"
test -s "$key.pub" || fail "PQC SSH public key missing"
test "$(stat -c '%a' "$key")" = 600 || fail "PQC SSH private key permissions are not 600"
printf '%s\n' "$key_output" | grep -Fq 'ssh-mldsa44-ed25519' || fail "PQC SSH public key not printed"
printf '%s\n' "$key_output" | grep -Fq 'must not replace the GitHub Ed25519 key' || fail "GitHub compatibility warning missing"
if bash "$script" ssh-pqc-key >/dev/null 2>&1; then
  fail "existing PQC SSH key must not be overwritten"
fi
printf '%s\n' "PQC system audit regression tests passed"
