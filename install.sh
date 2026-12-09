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

if [[ ${1:-} == security-pqc ]]; then
  shift
  exec bash "$ROOT/scripts/riceshower-security-pqc" "$@"
fi

if [[ -f "$ROOT/Cargo.toml" ]]; then
  CARGO=$(bash "$ROOT/scripts/bootstrap-rust.sh" "$CARGO")
  export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
  export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
  export PATH="$CARGO_HOME/bin:$PATH"
fi

if [[ -n $CARGO && -f "$ROOT/Cargo.toml" ]]; then
  NEED_GUI_BUILD_DEPS=0
  if ! command -v pkg-config >/dev/null 2>&1 || ! pkg-config --exists wayland-client xkbcommon xkbcommon-x11 egl; then
    NEED_GUI_BUILD_DEPS=1
  fi
  if [[ $NEED_GUI_BUILD_DEPS -eq 1 ]]; then
    sudo apt-get update
    sudo apt-get install -y pkg-config libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libx11-dev libxcb1-dev libxrandr-dev libxi-dev libxcursor-dev libxinerama-dev libxfixes-dev libxext-dev libegl1-mesa-dev libudev-dev
  fi
  "$CARGO" build --locked --quiet --release --bins --manifest-path "$ROOT/Cargo.toml"
  BINARY="$ROOT/target/release/noctalia-setup"
else
  BINARY="$ROOT/noctalia-setup"
  if [[ ! -x $BINARY ]]; then
    BINARY="$ROOT/target/release/noctalia-setup"
  fi
  if [[ -x $BINARY ]]; then
    printf 'Warning: using the bundled release binaries; they may not match a modified source checkout.\n' >&2
  fi
fi

if [[ ! -x $BINARY ]]; then
  printf 'No RiceShower CLI binary and no cargo found.\n' >&2
  printf 'Install Rust or use a release build.\n' >&2
  exit 1
fi

if "$BINARY" --manifest-dir "$ROOT/manifest" --dotfiles-dir "$ROOT/dotfiles" --profiles-dir "$ROOT/profiles" --apps-dir "$ROOT/apps" "$@"; then
  STATUS=0
else
  STATUS=$?
fi

HAS_COMMAND=0
for ARG in "$@"; do
  case "$ARG" in
    wizard|config|hardware|package-managers|list-apps|install-app|build|list-components|boot|configure-greeter|doctor|install|update|repair|uninstall|--help|-h|--version|-V)
      HAS_COMMAND=1
      ;;
  esac
done

SHOULD_INSTALL_APP=0
if [[ $HAS_COMMAND -eq 0 ]]; then
  SHOULD_INSTALL_APP=1
fi
for ARG in "$@"; do
  case "$ARG" in
    wizard|install|update) SHOULD_INSTALL_APP=1 ;;
    --dry-run) SHOULD_INSTALL_APP=0 ;;
  esac
done

if [[ $STATUS -eq 0 && $SHOULD_INSTALL_APP -eq 1 ]]; then
  bash "$ROOT/scripts/install-riceshower-app.sh" --bin-dir "$(dirname -- "$BINARY")" --data-root "$ROOT"
fi

exit "$STATUS"
