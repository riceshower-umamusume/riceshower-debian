local specs = require("riceshower.plugins")
local plugins = {}

for _, spec in ipairs(specs) do
  assert(type(spec) == "table")
  assert(type(spec[1]) == "string")
  plugins[spec[1]] = spec
end

for _, name in ipairs({
  "folke/lazy.nvim",
  "nvim-treesitter/nvim-treesitter",
  "neovim/nvim-lspconfig",
  "mason-org/mason.nvim",
  "mason-org/mason-lspconfig.nvim",
  "saghen/blink.cmp",
  "folke/snacks.nvim",
  "stevearc/conform.nvim",
  "stevearc/oil.nvim",
  "nvim-mini/mini.nvim",
}) do
  assert(plugins[name], "missing plugin spec: " .. name)
end

local modern_lsp = vim.fn.has("nvim-0.11") == 1
local modern_treesitter = vim.fn.has("nvim-0.12") == 1
assert(plugins["neovim/nvim-lspconfig"].version == (modern_lsp and "2.*" or "1.*"))
assert(plugins["mason-org/mason.nvim"].version == (modern_lsp and "2.*" or "1.*"))
assert(plugins["nvim-treesitter/nvim-treesitter"].branch == (modern_treesitter and "main" or "master"))

if modern_treesitter then
  assert(plugins["nvim-treesitter/nvim-treesitter"].dependencies[1] == "neovim-treesitter/treesitter-parser-registry")
else
  assert(#plugins["nvim-treesitter/nvim-treesitter"].dependencies == 0)
end

assert(type(require("riceshower.lsp").setup) == "function")
require("riceshower.options")
require("riceshower.keymaps")
print("Neovim runtime configuration passed on " .. vim.version().major .. "." .. vim.version().minor)
