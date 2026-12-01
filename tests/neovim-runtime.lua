local specs = require("riceshower.plugins")
local plugins = {}

for _, spec in ipairs(specs) do
  assert(type(spec) == "table")
  assert(type(spec[1]) == "string")
  plugins[spec[1]] = spec
end

for _, name in ipairs({
  "nvim-treesitter/nvim-treesitter",
  "neovim/nvim-lspconfig",
  "mason-org/mason.nvim",
  "saghen/blink.cmp",
  "folke/snacks.nvim",
  "stevearc/conform.nvim",
  "stevearc/oil.nvim",
  "nvim-mini/mini.nvim",
}) do
  assert(plugins[name], "missing plugin spec: " .. name)
end

assert(
  plugins["neovim/nvim-lspconfig"].dependencies[2][1] == "mason-org/mason-lspconfig.nvim"
)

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

require("riceshower.options")
require("riceshower.keymaps")

local mason_options
package.loaded["mason-lspconfig"] = {
  setup = function(options)
    mason_options = options
  end,
}
package.loaded["blink.cmp"] = {
  get_lsp_capabilities = function()
    return {}
  end,
}
local legacy_servers = {}
package.loaded["lspconfig"] = setmetatable({}, {
  __index = function(_, server)
    return {
      setup = function(options)
        legacy_servers[server] = options
      end,
    }
  end,
})

local modern_lsp = vim.fn.has("nvim-0.11") == 1
local native_servers = {}
local native_enabled
if modern_lsp then
  vim.lsp.config = function(server, options)
    native_servers[server] = options
  end
  vim.lsp.enable = function(servers)
    native_enabled = servers
  end
end

require("riceshower.lsp").setup()
assert(mason_options.ensure_installed[1] == "lua_ls")
if modern_lsp then
  assert(mason_options.automatic_enable == false)
  assert(native_servers.lua_ls)
  assert(native_enabled and #native_enabled == 8)
  assert(next(legacy_servers) == nil)
else
  assert(mason_options.automatic_enable == nil)
  assert(legacy_servers.lua_ls)
  assert(#vim.tbl_keys(legacy_servers) == 8)
  assert(next(native_servers) == nil)
end

print("Neovim runtime configuration passed on " .. vim.version().major .. "." .. vim.version().minor)
