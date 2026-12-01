#!/usr/bin/env bash
set -Eeuo pipefail

if [ -n "${ZSH_VERSION:-}" ]; then
  printf 'install.sh must run with bash: use ./install.sh or bash install.sh, not zsh install.sh.\n' >&2
  exit 1
fi

ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
CARGO=${CARGO:-}

if [[ ${EUID} -eq 0 ]]; then
  if [[ -n ${SUDO_USER:-} && ${SUDO_USER} != root ]]; then
    exec sudo -u "$SUDO_USER" -H -- "$0" "$@"
  fi
  printf 'Do not run this installer as root. Run it as your normal user; it uses sudo only for packages and /usr/local.\n' >&2
  exit 1
fi

if [[ -z $CARGO ]]; then
  if command -v cargo >/dev/null 2>&1; then
    CARGO=$(command -v cargo)
  elif [[ -x "$HOME/.cargo/bin/cargo" ]]; then
    CARGO="$HOME/.cargo/bin/cargo"
  fi
fi

# Prefer Cargo so a pulled source update cannot silently run an older cached binary.
if [[ -n $CARGO ]]; then
  exec "$CARGO" run --locked --quiet --release --manifest-path "$ROOT/Cargo.toml" -- \
    --manifest-dir "$ROOT/manifest" --dotfiles-dir "$ROOT/dotfiles" --profiles-dir "$ROOT/profiles" --apps-dir "$ROOT/apps" "$@"
fi

# A prebuilt binary is only a fallback when Cargo is unavailable.
if [[ -x "$ROOT/target/release/noctalia-setup" ]]; then
  printf 'Warning: Cargo is unavailable; using the existing release binary, which may not match the checked-out source.\n' >&2
  exec "$ROOT/target/release/noctalia-setup" --manifest-dir "$ROOT/manifest" --dotfiles-dir "$ROOT/dotfiles" --profiles-dir "$ROOT/profiles" --apps-dir "$ROOT/apps" "$@"
fi

printf 'No noctalia-setup binary and no cargo found.\n' >&2
printf 'Install Rust or use a release build.\n' >&2
exit 1
