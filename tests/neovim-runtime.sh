#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
command -v nvim >/dev/null 2>&1 || {
    printf '%s\\n' "Neovim is required for runtime configuration tests" >&2
    exit 1
}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
XDG_DATA_HOME="$tmp" NVIM_APPNAME="riceshower-test" nvim --headless -u NONE \
    -c "set runtimepath^=$root/dotfiles/files/nvim" \
    -c "luafile $root/tests/neovim-runtime.lua" \
    -c "qa!"
