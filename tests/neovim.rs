use std::fs;
use std::path::Path;

#[test]
fn terminal_profile_includes_neovim_runtime_dependencies() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let profile: toml::Value =
        toml::from_str(&fs::read_to_string(root.join("profiles/terminal.toml")).unwrap()).unwrap();
    let packages = profile["packages"].as_array().unwrap();
    for package in [
        "neovim", "fzf", "ripgrep", "fd-find", "unzip", "curl", "nodejs", "npm", "python3",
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
                entry["target"].as_str() == Some(target)
                    && entry["source"].as_str() == Some(source)
            }),
            "dotfiles manifest does not register {target}"
        );
        assert!(
            root.join("dotfiles/files").join(source).is_file(),
            "Neovim source file is missing: {source}"
        );
    }
}
