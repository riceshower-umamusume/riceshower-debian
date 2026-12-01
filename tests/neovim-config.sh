#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
profile="$root/profiles/terminal.toml"
manifest="$root/dotfiles/manifest.toml"
config="$root/dotfiles/files/nvim/init.lua"
plugins="$root/dotfiles/files/nvim/lua/riceshower/plugins.lua"
lsp="$root/dotfiles/files/nvim/lua/riceshower/lsp.lua"
test -f "$config"
test -f "$plugins"
test -f "$lsp"
grep -q '"neovim"' "$profile"
grep -q 'id = "neovim-config"' "$manifest"
grep -q 'target = ".config/nvim/init.lua"' "$manifest"
grep -q 'target = ".config/nvim/lua/riceshower/plugins.lua"' "$manifest"
grep -q 'blink.cmp' "$plugins"
grep -q 'nvim-lspconfig' "$plugins"
grep -q 'conform.nvim' "$plugins"
grep -q 'nvim-treesitter' "$plugins"
grep -q 'mini.nvim' "$plugins"
grep -q 'mason-lspconfig' "$plugins"
grep -q 'ensure_installed' "$lsp"
if grep -qi 'lazyvim' "$config" "$plugins"; then
  printf '%s\n' "Neovim config must not depend on LazyVim" >&2
  exit 1
fi
printf '%s\n' "Neovim configuration contract passed"
