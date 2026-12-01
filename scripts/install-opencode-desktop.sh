#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
case "${1:-}" in
  --dry-run)
    shift
    exec "$root/install.sh" --dry-run install-app opencode-desktop "$@"
    ;;
  --help|-h)
    printf '%s\n' "Usage: $0 [--dry-run]" "Installs the official OpenCode Desktop GUI for the detected Debian architecture."
    exit 0
    ;;
esac
exec "$root/install.sh" install-app opencode-desktop "$@"
