use std::fs;
use std::path::Path;

#[test]
fn terminal_profile_includes_neovim_runtime_dependencies() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let profile: toml::Value =
        toml::from_str(&fs::read_to_string(root.join("profiles/terminal.toml")).unwrap()).unwrap();
    let packages = profile["packages"].as_array().unwrap();
    for package in [
        "neovim",
        "tree-sitter-cli",
        "fzf",
        "ripgrep",
        "fd-find",
        "unzip",
        "curl",
        "nodejs",
        "npm",
        "python3",
        "rustfmt",
        "wl-clipboard",
        "xclip",
    ] {
        assert!(
            packages.iter().any(|value| value.as_str() == Some(package)),
            "terminal profile is missing {package}"
        );
    }
}

#[test]
fn neovim_configuration_is_managed_as_dotfiles() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest: toml::Value =
        toml::from_str(&fs::read_to_string(root.join("dotfiles/manifest.toml")).unwrap()).unwrap();
    let files = manifest["files"].as_array().unwrap();
    let expected = [
        (".config/nvim/init.lua", "nvim/init.lua"),
        (
            ".config/nvim/lua/riceshower/options.lua",
            "nvim/lua/riceshower/options.lua",
        ),
        (
            ".config/nvim/lua/riceshower/plugins.lua",
            "nvim/lua/riceshower/plugins.lua",
        ),
        (
            ".config/nvim/lua/riceshower/lsp.lua",
            "nvim/lua/riceshower/lsp.lua",
        ),
        (
            ".config/nvim/lua/riceshower/keymaps.lua",
            "nvim/lua/riceshower/keymaps.lua",
        ),
    ];
    for (target, source) in expected {
        assert!(
            files.iter().any(|entry| {
                entry["target"].as_str() == Some(target) && entry["source"].as_str() == Some(source)
            }),
            "dotfiles manifest does not register {target}"
        );
        assert!(
            root.join("dotfiles/files").join(source).is_file(),
            "Neovim source file is missing: {source}"
        );
    }
}

#[test]
fn neovim_uses_a_maintained_modular_plugin_stack_not_a_distribution() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let plugins =
        fs::read_to_string(root.join("dotfiles/files/nvim/lua/riceshower/plugins.lua")).unwrap();
    let expected = [
        "folke/lazy.nvim",
        "nvim-treesitter/nvim-treesitter",
        "neovim/nvim-lspconfig",
        "mason-org/mason.nvim",
        "saghen/blink.cmp",
        "folke/snacks.nvim",
        "lewis6991/gitsigns.nvim",
        "stevearc/conform.nvim",
        "stevearc/oil.nvim",
        "nvim-mini/mini.nvim",
    ];
    let init = fs::read_to_string(root.join("dotfiles/files/nvim/init.lua")).unwrap();
    let stack = format!("{init}{plugins}");
    for plugin in expected {
        assert!(stack.contains(plugin), "Neovim stack is missing {plugin}");
    }
    assert!(stack.contains("mini.statusline"));
    assert!(stack.contains("mini.indentscope"));
    assert!(!stack.contains("ibhagwan/fzf-lua"));
    assert!(!stack.contains("nvim-lualine/lualine.nvim"));
    assert!(!stack.contains("LazyVim"));
}
