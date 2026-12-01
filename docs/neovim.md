# RiceShower Neovim

RiceShower installs Neovim from Debian APT and applies a first-party modular configuration through the existing dotfiles manager. It does not install LazyVim or another Neovim distribution.

## Design

- `lazy.nvim` is used only as a plugin manager. The configuration itself is maintained in `dotfiles/files/nvim`.
- `nvim-lspconfig` and Mason provide language-server setup and installation.
- `blink.cmp` provides completion and signature help.
- `nvim-treesitter` provides syntax trees and highlighting.
- `snacks.nvim` provides the fuzzy picker, notifications, dashboard and focused editing modes; its picker automatically detects `fdfind`, `ripgrep` or `find`.
- `gitsigns.nvim` provides Git hunks and inline blame.
- `conform.nvim` formats on save and falls back to LSP formatting when an external formatter is unavailable.
- `oil.nvim` provides a buffer-based file manager.
- `mini.nvim` supplies text objects, surround, pairs and icons.
- Tokyo Night, `mini.statusline`, `mini.indentscope` and which-key provide the theme, statusline, indentation scope and key discovery.

Plugin releases are selected by the installed Neovim API: Neovim 0.10 uses the 1.x LSP/Mason family and legacy Treesitter branch; Neovim 0.11 uses the native LSP API and 2.x LSP/Mason family with legacy Treesitter; Neovim 0.12 uses the native LSP API and the rewritten Treesitter main branch. Blink stays on its 1.x line.

## Language servers

Mason installs these servers on first startup:

- Lua: `lua_ls`
- Rust: `rust_analyzer`
- Bash: `bashls`
- JSON: `jsonls`
- YAML: `yamlls`
- TOML: `taplo`
- Markdown: `marksman`
- Python: `pyright`

Mason also installs Stylua, Black, Prettier and shfmt. Rust formatting uses Debian's `rustfmt` package. Additional language servers and formatters can be installed with `:Mason`.

## Main keymaps

| Key | Action |
| --- | --- |
| `Space ff` | Find files with Snacks picker |
| `Space fg` | Search text in project with Snacks picker |
| `Space fb` | Switch buffers |
| `Space e` | Open Oil file manager |
| `Space gs` | Git status |
| `Space f` | Format buffer |
| `gd` / `gr` / `K` | Definition / references / hover |
| `Space ca` / `Space rn` | Code action / rename |
| `]d` / `[d` | Next / previous diagnostic |
| `Space w` | Save |
| `Space q` | Quit |

Use `:Tutor` for the built-in Neovim tutorial. Use `:Lazy` to inspect plugin status, `:Mason` for language tools and `:ConformInfo` to inspect formatter availability.

## Installation behavior

The terminal profile installs Neovim, fzf, ripgrep, fd-find, Git, curl, unzip, Python, Node.js/npm, Rust formatting and Wayland/X11 clipboard helpers. The package manager suite already provisions pnpm when enabled.

On first launch, `lazy.nvim` clones the plugin manager, then plugins, Treesitter parsers and Mason tools are downloaded. This requires network access and may take a few minutes. Later launches use the local plugin cache.

The dotfiles manager preserves an existing unmanaged `~/.config/nvim` rather than overwriting a personal configuration. Back up or move an existing configuration if you want RiceShower's configuration to become active. Managed files are recorded in the normal dotfiles state and use the standard backup behavior.

## Debian compatibility

Neovim is installed from the distro package rather than compiled from source. Debian 13 provides Neovim 0.10, while Debian testing and Sid provide newer releases. The plugin set detects Neovim 0.10, 0.11 and 0.12 and selects compatible LSP/Mason and Treesitter APIs.
