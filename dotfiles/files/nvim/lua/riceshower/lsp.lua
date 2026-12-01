local servers = {
  "lua_ls",
  "rust_analyzer",
  "bashls",
  "jsonls",
  "yamlls",
  "taplo",
  "marksman",
  "pyright",
}

local function on_attach(_, bufnr)
  local map = function(lhs, rhs, description)
    vim.keymap.set("n", lhs, rhs, { buffer = bufnr, desc = description })
  end

  map("gd", vim.lsp.buf.definition, "Go to definition")
  map("gD", vim.lsp.buf.declaration, "Go to declaration")
  map("gr", vim.lsp.buf.references, "Find references")
  map("gI", vim.lsp.buf.implementation, "Go to implementation")
  map("K", vim.lsp.buf.hover, "Hover documentation")
  map("<leader>ca", vim.lsp.buf.code_action, "Code action")
  map("<leader>rn", vim.lsp.buf.rename, "Rename symbol")
  map("<leader>D", vim.lsp.buf.type_definition, "Type definition")
end

local function setup()
  local modern_lsp = vim.fn.has("nvim-0.11") == 1
  require("mason").setup()
  local mason_options = { ensure_installed = servers }
  if modern_lsp then
    mason_options.automatic_enable = false
  end
  require("mason-lspconfig").setup(mason_options)

  local capabilities = require("blink.cmp").get_lsp_capabilities()
  local server_options = {
    capabilities = capabilities,
    on_attach = on_attach,
    settings = {
      Lua = {
        diagnostics = { globals = { "vim" } },
        workspace = { checkThirdParty = false },
        telemetry = { enable = false },
      },
    },
  }

  for _, server in ipairs(servers) do
    if server == "lua_ls" then
      if modern_lsp then
        vim.lsp.config(server, server_options)
      else
        require("lspconfig")[server].setup(server_options)
      end
    elseif modern_lsp then
      vim.lsp.config(server, {
        capabilities = capabilities,
        on_attach = on_attach,
      })
    else
      require("lspconfig")[server].setup({
        capabilities = capabilities,
        on_attach = on_attach,
      })
    end
  end

  if modern_lsp then
    vim.lsp.enable(servers)
  end
end

return { setup = setup }
