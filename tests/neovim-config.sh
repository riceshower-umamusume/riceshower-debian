#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
profile="$root/profiles/terminal.toml"
manifest="$root/dotfiles/manifest.toml"
config="$root/dotfiles/files/nvim/init.lua"
plugins="$root/dotfiles/files/nvim/lua/riceshower/plugins.lua"
lsp="$root/dotfiles/files/nvim/lua/riceshower/lsp.lua"
keymaps="$root/dotfiles/files/nvim/lua/riceshower/keymaps.lua"
test -f "$config"
test -f "$plugins"
test -f "$lsp"
test -f "$keymaps"
grep -q '"neovim"' "$profile"
grep -q 'target = ".config/nvim/init.lua"' "$manifest"
grep -q 'target = ".config/nvim/lua/riceshower/plugins.lua"' "$manifest"
grep -q 'target = ".config/nvim/lua/riceshower/lsp.lua"' "$manifest"
grep -q 'blink.cmp' "$plugins"
grep -q 'nvim-lspconfig' "$plugins"
grep -q 'conform.nvim' "$plugins"
grep -q 'nvim-treesitter' "$plugins"
grep -q 'mini.nvim' "$plugins"
grep -q 'fzf-lua' "$plugins"
grep -q 'folke/lazy.nvim.git' "$config"
if grep -qi 'LazyVim' "$config" "$plugins" "$lsp" "$keymaps"; then
  printf '%s\n' "Neovim config must not depend on LazyVim" >&2
  exit 1
fi
printf '%s\n' "Neovim configuration contract passed"
