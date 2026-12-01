local modern_lsp = vim.fn.has("nvim-0.11") == 1
local treesitter_branch = vim.fn.has("nvim-0.12") == 1 and "main" or "master"
local lsp_version = modern_lsp and "2.*" or "1.*"
local mason_repo = modern_lsp and "mason-org/mason.nvim" or "williamboman/mason.nvim"
local mason_lspconfig_repo = modern_lsp and "mason-org/mason-lspconfig.nvim" or "williamboman/mason-lspconfig.nvim"
local parsers = {
  "bash",
  "c",
  "diff",
  "html",
  "json",
  "lua",
  "luadoc",
  "markdown",
  "markdown_inline",
  "python",
  "query",
  "rust",
  "toml",
  "vim",
  "vimdoc",
  "yaml",
}

return {
  {
    "folke/tokyonight.nvim",
    lazy = false,
    priority = 1000,
    config = function()
      vim.cmd.colorscheme("tokyonight-night")
    end,
  },
  {
    "nvim-treesitter/nvim-treesitter",
    branch = treesitter_branch,
    build = ":TSUpdate",
    dependencies = treesitter_branch == "main" and {
      "neovim-treesitter/treesitter-parser-registry",
    } or {},
    config = function()
      if vim.fn.has("nvim-0.12") == 1 then
        require("nvim-treesitter").setup()
        require("nvim-treesitter").install(parsers)
        vim.api.nvim_create_autocmd("FileType", {
          pattern = {
            "sh",
            "c",
            "diff",
            "html",
            "json",
            "lua",
            "markdown",
            "python",
            "query",
            "rust",
            "toml",
            "vim",
            "vimdoc",
            "yaml",
          },
          callback = function()
            pcall(vim.treesitter.start)
          end,
        })
      else
        require("nvim-treesitter.configs").setup({
          ensure_installed = parsers,
          highlight = { enable = true },
          indent = { enable = true },
        })
      end
    end,
  },
  {
    "mason-org/mason.nvim",
    version = lsp_version,
    opts = {},
  },
  {
    "neovim/nvim-lspconfig",
    version = lsp_version,
    dependencies = {
      { mason_repo, version = lsp_version },
      { mason_lspconfig_repo, version = lsp_version },
      "saghen/blink.cmp",
    },
    config = function()
      require("riceshower.lsp").setup()
    end,
  },
  {
    "saghen/blink.cmp",
    version = "1.*",
    dependencies = { "rafamadriz/friendly-snippets" },
    opts = {
      keymap = { preset = "default" },
      appearance = { nerd_font_variant = "mono" },
      completion = {
        documentation = { auto_show = true, auto_show_delay_ms = 400 },
      },
      sources = { default = { "lsp", "path", "snippets", "buffer" } },
      signature = { enabled = true },
      fuzzy = { implementation = "lua" },
    },
  },
  {
    "folke/snacks.nvim",
    priority = 1000,
    lazy = false,
    opts = {
      bigfile = { enabled = true },
      explorer = { enabled = true },
      indent = { enabled = true },
      input = { enabled = true },
      notifier = { enabled = true },
      picker = {
        enabled = true,
        sources = {
          files = { cmd = "fdfind" },
        },
      },
      quickfile = { enabled = true },
      scope = { enabled = true },
      words = { enabled = true },
    },
  },
  {
    "lewis6991/gitsigns.nvim",
    opts = {
      signs = {
        add = { text = "+" },
        change = { text = "~" },
        delete = { text = "_" },
        topdelete = { text = "‾" },
        changedelete = { text = "~" },
      },
      on_attach = function(buffer)
        local gs = package.loaded.gitsigns
        local map = function(lhs, rhs, description)
          vim.keymap.set("n", lhs, rhs, { buffer = buffer, desc = description })
        end
        map("]c", gs.next_hunk, "Next Git hunk")
        map("[c", gs.prev_hunk, "Previous Git hunk")
        map("<leader>hs", gs.stage_hunk, "Stage hunk")
        map("<leader>hr", gs.reset_hunk, "Reset hunk")
        map("<leader>hp", gs.preview_hunk, "Preview hunk")
        map("<leader>hb", gs.blame_line, "Blame line")
      end,
    },
  },
  {
    "WhoIsSethDaniel/mason-tool-installer.nvim",
    dependencies = { { mason_repo, version = lsp_version } },
    opts = {
      ensure_installed = { "stylua", "black", "prettier", "shfmt" },
      auto_update = false,
      run_on_start = true,
    },
  },
  {
    "stevearc/conform.nvim",
    opts = {
      format_on_save = { timeout_ms = 1500, lsp_format = "fallback" },
      formatters_by_ft = {
        lua = { "stylua" },
        python = { "black" },
        sh = { "shfmt" },
        bash = { "shfmt" },
        json = { "prettier" },
        yaml = { "prettier" },
        javascript = { "prettier" },
        javascriptreact = { "prettier" },
        typescript = { "prettier" },
        typescriptreact = { "prettier" },
        html = { "prettier" },
        css = { "prettier" },
        markdown = { "prettier" },
        rust = { "rustfmt" },
      },
    },
  },
  {
    "stevearc/oil.nvim",
    dependencies = { "nvim-tree/nvim-web-devicons" },
    opts = { view_options = { show_hidden = true } },
  },
  {
    "nvim-mini/mini.nvim",
    version = false,
    config = function()
      require("mini.ai").setup()
      require("mini.surround").setup()
      require("mini.pairs").setup()
      require("mini.icons").setup()
      require("mini.statusline").setup({ use_icons = false })
      require("mini.indentscope").setup({ symbol = "│" })
    end,
  },
  {
    "folke/which-key.nvim",
    opts = {},
  },
}
