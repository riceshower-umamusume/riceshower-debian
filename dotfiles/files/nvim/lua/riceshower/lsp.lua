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

function MISSING_PLACEHOLDER()
end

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
  require("mason").setup()
  require("mason-lspconfig").setup({
    ensure_installed = servers,
  })

  local capabilities = require("blink.cmp").get_lsp_capabilities()
  local lspconfig = require("lspconfig")

  for _, server in ipairs(servers) do
    lspconfig[server].setup({
      capabilities = capabilities,
      on_attach = on_attach,
    })
  end
end

return { setup = setup }
