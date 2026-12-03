#!/bin/sh
set -eu

fail() {
  printf 'PQC live-probe regression: %s\n' "$*" >&2
  exit 1
}

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
script="$root/scripts/riceshower-security-pqc"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
mkdir -p "$tmp/bin" "$tmp/home"
export HOME="$tmp/home"
export PATH="$tmp/bin:$PATH"
export PROBE_MODE=pqc

cat > "$tmp/bin/ssh" <<'STUB'
#!/bin/sh
case "$*" in
  *"-Q kex"*)
    printf '%s\n' 'mlkem768x25519-sha256' 'sntrup761x25519-sha512@openssh.com' 'curve25519-sha256'
    exit 0
    ;;
esac
printf '%s\n' "$*" >> "$HOME/ssh-args"
if [ "$PROBE_MODE" = pqc ]; then
  printf '%s\n' 'debug1: kex: algorithm: mlkem768x25519-sha256' >&2
else
  printf '%s\n' 'debug1: kex: algorithm: curve25519-sha256' >&2
fi
exit 255
STUB

cat > "$tmp/bin/openssl" <<'STUB'
#!/bin/sh
case "$1" in
  version)
    printf '%s\n' 'OpenSSL 3.5.0 test'
    ;;
  s_client)
    printf '%s\n' "$*" >> "$HOME/tls-args"
    if [ "$PROBE_MODE" = pqc ]; then
      printf '%s\n' 'CONNECTION ESTABLISHED' 'Protocol version: TLSv1.3' 'Ciphersuite: TLS_AES_256_GCM_SHA384' 'Peer Temp Key: X25519MLKEM768'
    else
      printf '%s\n' 'CONNECTION ESTABLISHED' 'Protocol version: TLSv1.3' 'Ciphersuite: TLS_AES_256_GCM_SHA384' 'Peer Temp Key: X25519'
    fi
    ;;
  *)
    exit 0
    ;;
esac
STUB
chmod +x "$tmp/bin/ssh" "$tmp/bin/openssl"

ssh_output=$(bash "$script" probe-ssh example.test)
printf '%s\n' "$ssh_output" | grep -Fq 'PQC hybrid key exchange negotiated: mlkem768x25519-sha256' || fail "SSH probe did not report negotiated ML-KEM hybrid KEX"
grep -Fq -- '-F /dev/null' "$HOME/ssh-args" || fail "SSH probe must ignore user config to make the probe reproducible"
grep -Fq 'StrictHostKeyChecking=no' "$HOME/ssh-args" || fail "SSH probe must avoid modifying known_hosts or trusting host keys"
grep -Fq 'IdentityAgent=none' "$HOME/ssh-args" || fail "SSH probe must not use the user's SSH agent"

tls_output=$(bash "$script" probe-tls example.test)
printf '%s\n' "$tls_output" | grep -Fq 'PQC hybrid TLS key exchange negotiated: X25519MLKEM768' || fail "TLS probe did not report negotiated hybrid group"

export PROBE_MODE=classical
if ssh_output=$(bash "$script" probe-ssh legacy.example.test); then
  fail "classical-only SSH probe should return a warning status"
fi
printf '%s\n' "$ssh_output" | grep -Fq 'Classical-only SSH key exchange negotiated: curve25519-sha256' || fail "SSH probe must explicitly identify classical-only negotiation"

if tls_output=$(bash "$script" probe-tls legacy.example.test); then
  fail "classical-only TLS probe should return a warning status"
fi
printf '%s\n' "$tls_output" | grep -Fq 'Classical-only TLS key exchange negotiated: X25519' || fail "TLS probe must explicitly identify classical-only negotiation"

if bash "$script" probe-ssh '-oProxyCommand=touch /tmp/pqc-probe-injection' >/dev/null 2>&1; then
  fail "SSH probe must reject option-like host input"
fi
if bash "$script" probe-tls 'example.test;touch /tmp/pqc-probe-injection' >/dev/null 2>&1; then
  fail "TLS probe must reject shell metacharacters in host input"
fi

printf '%s\n' "PQC live SSH/TLS negotiation probe tests passed"
