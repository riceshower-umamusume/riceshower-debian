#!/bin/sh
set -eu
fail() { printf 'PQC live-probe regression: %s\n' "$*" >&2; exit 1; }
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
script="$root/scripts/riceshower-security-pqc"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
mkdir -p "$tmp/bin" "$tmp/home"
export HOME="$tmp/home" PATH="$tmp/bin:$PATH" PROBE_MODE=pqc

cat > "$tmp/bin/ssh" <<'STUB'
#!/bin/sh
case "$*" in
  *"-Q kex"*) printf '%s\n' 'mlkem768x25519-sha256' 'sntrup761x25519-sha512@openssh.com' 'curve25519-sha256'; exit 0 ;;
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
  version) printf '%s\n' 'OpenSSL 3.5.0 test' ;;
  s_client)
    printf '%s\n' "$*" >> "$HOME/tls-args"
    if [ "$PROBE_MODE" = badcert ]; then
      printf '%s\n' 'Verification error: hostname mismatch' 'Peer Temp Key: X25519MLKEM768'
    elif [ "$PROBE_MODE" = pqc ]; then
      printf '%s\n' 'CONNECTION ESTABLISHED' 'Protocol version: TLSv1.3' 'Ciphersuite: TLS_AES_256_GCM_SHA384' 'Verification: OK' 'Peer Temp Key: X25519MLKEM768'
    else
      printf '%s\n' 'CONNECTION ESTABLISHED' 'Protocol version: TLSv1.3' 'Ciphersuite: TLS_AES_256_GCM_SHA384' 'Verification: OK' 'Peer Temp Key: X25519'
    fi
    ;;
  *) exit 0 ;;
esac
STUB
chmod +x "$tmp/bin/ssh" "$tmp/bin/openssl"

ssh_output=$(bash "$script" probe-ssh example.test)
printf '%s\n' "$ssh_output" | grep -Fq 'PQC hybrid key exchange negotiated: mlkem768x25519-sha256' || fail "SSH probe did not report negotiated ML-KEM hybrid KEX"
printf '%s\n' "$ssh_output" | grep -Fq 'does not verify server identity' || fail "SSH probe must disclose that server identity is not verified"
grep -Fq -- '-F /dev/null' "$HOME/ssh-args" || fail "SSH probe must ignore user config"
grep -Fq 'StrictHostKeyChecking=no' "$HOME/ssh-args" || fail "SSH probe must not persist host keys"
grep -Fq 'IdentityAgent=none' "$HOME/ssh-args" || fail "SSH probe must not use the user's SSH agent"

tls_output=$(bash "$script" probe-tls example.test)
printf '%s\n' "$tls_output" | grep -Fq 'PQC hybrid TLS key exchange negotiated: X25519MLKEM768' || fail "TLS probe did not report negotiated hybrid group"
grep -Fq -- '-verify_return_error' "$HOME/tls-args" || fail "TLS probe must fail on certificate verification errors"
grep -Fq -- '-verify_hostname example.test' "$HOME/tls-args" || fail "TLS probe must verify the requested hostname"
grep -Fq -- '-CApath /etc/ssl/certs' "$HOME/tls-args" || fail "TLS probe must use the system CA trust store"

export PROBE_MODE=classical
if ssh_output=$(bash "$script" probe-ssh legacy.example.test); then fail "classical-only SSH probe should return a warning status"; fi
printf '%s\n' "$ssh_output" | grep -Fq 'Classical-only SSH key exchange negotiated: curve25519-sha256' || fail "SSH probe must identify classical-only negotiation"
if tls_output=$(bash "$script" probe-tls legacy.example.test); then fail "classical-only TLS probe should return a warning status"; fi
printf '%s\n' "$tls_output" | grep -Fq 'Classical-only TLS key exchange negotiated: X25519' || fail "TLS probe must identify classical-only negotiation"

export PROBE_MODE=badcert
if tls_output=$(bash "$script" probe-tls untrusted.example.test); then fail "TLS probe must reject certificate verification failure"; fi
printf '%s\n' "$tls_output" | grep -Fq 'certificate/hostname verification failed' || fail "TLS probe must explain certificate verification failure"
if bash "$script" probe-ssh '-oProxyCommand=touch /tmp/pqc-probe-injection' >/dev/null 2>&1; then fail "SSH probe must reject option-like host input"; fi
if bash "$script" probe-tls 'example.test;touch /tmp/pqc-probe-injection' >/dev/null 2>&1; then fail "TLS probe must reject shell metacharacters"; fi
printf '%s\n' "PQC live SSH/TLS negotiation probe tests passed"
