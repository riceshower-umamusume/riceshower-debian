#!/usr/bin/env bash
set -Eeuo pipefail

BIN_DIR=""
DATA_ROOT=""
while (($#)); do
  case "$1" in
    --bin-dir)
      BIN_DIR="\${2:?missing value for --bin-dir}"
      shift 2
      ;;
    --data-root)
      DATA_ROOT="\${2:?missing value for --data-root}"
      shift 2
      ;;
    *)
      printf 'Unknown argument: %s\n' "$1" >&2
      exit 2
      ;;
  esac
done

: "\${HOME:?HOME must be set}"
: "\${BIN_DIR:?--bin-dir is required}"
: "\${DATA_ROOT:?--data-root is required}"

for binary in riceshower riceshower-gui; do
  if [[ ! -x "$BIN_DIR/$binary" ]]; then
    printf 'Missing executable: %s\n' "$BIN_DIR/$binary" >&2
    exit 1
  fi
done

for directory in manifest dotfiles profiles apps scripts; do
  if [[ ! -d "$DATA_ROOT/$directory" ]]; then
    printf 'Missing application data directory: %s\n' "$DATA_ROOT/$directory" >&2
    exit 1
  fi
done

BIN_HOME="$HOME/.local/bin"
DATA_HOME="\${XDG_DATA_HOME:-$HOME/.local/share}"
APP_DATA="$DATA_HOME/riceshower"
DESKTOP_HOME="$DATA_HOME/applications"

install -d -m 0755 "$BIN_HOME" "$APP_DATA" "$DESKTOP_HOME"
install -m 0755 "$BIN_DIR/riceshower" "$BIN_HOME/riceshower"
install -m 0755 "$BIN_DIR/riceshower-gui" "$BIN_HOME/riceshower-gui"

for directory in manifest dotfiles profiles apps scripts; do
  cp -a "$DATA_ROOT/$directory" "$APP_DATA/"
done

cat > "$DESKTOP_HOME/riceshower.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=RiceShower
GenericName=Debian Desktop Manager
Comment=Install and manage the RiceShower Debian desktop
Exec="$BIN_HOME/riceshower-gui"
Terminal=false
Categories=System;Settings;
StartupNotify=true
EOF
chmod 0644 "$DESKTOP_HOME/riceshower.desktop"

printf 'RiceShower CLI installed: %s/riceshower\n' "$BIN_HOME"
printf 'RiceShower GUI installed: %s/riceshower-gui\n' "$BIN_HOME"
printf 'Desktop launcher installed: %s/riceshower.desktop\n' "$DESKTOP_HOME"
case ":$PATH:" in
  *":$BIN_HOME:"*) ;;
  *) printf 'Add %s to PATH if your shell does not already include it.\n' "$BIN_HOME" ;;
esac
