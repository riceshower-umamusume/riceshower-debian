#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
python3 - "$root" <<'PY'
import pathlib
import sys
import tomllib

root = pathlib.Path(sys.argv[1])
profile = tomllib.loads((root / "profiles/terminal.toml").read_text())
tools = set(profile.get("source_tools", []))
assert "yazi" in tools, "terminal profile is missing the Yazi source tool"
assert "kitty" in profile["packages"], "terminal profile should provide Kitty as a terminal option"
assert {"file", "ffmpeg", "7zip", "jq", "poppler-utils", "xdg-utils"} <= set(profile["packages"])

manifest = tomllib.loads((root / "manifest/tools/yazi.toml").read_text())
assert manifest["repo"] == "https://github.com/sxyazi/yazi"
assert manifest["build_system"] == "cargo"
assert {"cargo", "rustc", "cc", "ld"} <= set(manifest["build_tools"]), "Yazi must declare the complete Rust/C toolchain"
assert {"lld", "build-essential"} <= set(manifest["build_dependencies"]), "Yazi upstream release profile requires LLD and native build essentials"
assert all(not manifest["build_requirements"][key]["pkg_config"] for key in ("lld", "build-essential"))
assert {"lld", "build-essential"} <= set(manifest["build_dependencies"]), "Yazi upstream release profile requires LLD and native build essentials"
distro = tomllib.loads((root / "manifest/distros/debian-sid.toml").read_text())
assert distro["package_map"]["ld"] == "binutils", "Debian Sid must map linker to binutils"
assert distro["package_map"]["cc"] == "gcc", "Debian Sid must map C compiler to gcc"
assert distro["package_map"]["build-essential"] == "build-essential"
assert distro["package_map"]["cargo"] == "cargo"
assert distro["package_map"]["rustc"] == "rustc"
assert manifest["required"] is True
assert set(manifest["cargo_packages"]) == {"yazi-fm", "yazi-cli"}
assert set(manifest["artifacts"]) == {"bin/yazi", "bin/ya"}
assert len(manifest["ref"]) == 40

for distro_id in ("debian-sid", "debian-testing", "debian-stable"):
    distro = tomllib.loads((root / f"manifest/distros/{distro_id}.toml").read_text())
    for tool, package in (("cargo", "cargo"), ("rustc", "rustc"), ("cc", "gcc"), ("ld", "binutils"), ("build-essential", "build-essential"), ("lld", "lld")):
        assert distro["package_map"].get(tool) == package, f"{distro_id} must map {tool} to {package}"

install = (root / "src/commands/install.rs").read_text()
assert "source_tool_build_packages" in install, "install must add selected source-tool build packages to apt plan"
assert "tool_build_packages" in install, "source-tool build packages must be installed before source builds"

starship = tomllib.loads((root / "manifest/tools/starship.toml").read_text())
assert {"cargo", "rustc"} <= set(starship.get("build_tools", []))

dotfiles = tomllib.loads((root / "dotfiles/manifest.toml").read_text())
ids = [item["id"] for item in dotfiles["files"]]
targets = [item["target"] for item in dotfiles["files"]]
assert len(ids) == len(set(ids)), "dotfiles manifest contains duplicate IDs"
assert len(targets) == len(set(targets)), "dotfiles manifest deploys duplicate targets"
assert any(
    item["source"] == "yazi/yazi.toml"
    and item["target"] == ".config/yazi/yazi.toml"
    for item in dotfiles["files"]
), "Yazi config is not managed by the dotfiles manifest"

yazi = tomllib.loads((root / "dotfiles/files/yazi/yazi.toml").read_text())
assert yazi["mgr"]["show_hidden"] is True
assert yazi["opener"]["edit"][0]["run"] == "$EDITOR %s"
assert yazi["open"]["prepend_rules"][0]["mime"] == "text/*"

luciole = tomllib.loads((root / "dotfiles/files/luciole/config.toml").read_text())
assert luciole["browser"]["terminal_command"] == "", "Luciole must auto-discover the user-selected terminal"

mimeapps = (root / "dotfiles/files/mimeapps.list").read_text()
assert "inode/directory=dev.noctalia.luciole.desktop;" in mimeapps
assert "text/plain=riceshower-neovim.desktop;" in mimeapps
assert "application/json=riceshower-neovim.desktop;" in mimeapps
desktop = (root / "dotfiles/files/applications/riceshower-neovim.desktop").read_text()
assert "Exec=nvim %F" in desktop
assert "Terminal=true" in desktop

environment = (root / "dotfiles/files/environment.d/10-editor.conf").read_text()
for setting in ("EDITOR=nvim", "VISUAL=nvim", "SUDO_EDITOR=nvim"):
    assert setting in environment, f"systemd user environment missing {setting}"
assert "TERMINAL=" not in environment, "terminal emulator must remain user-controlled"

nvim_plugins = (root / "dotfiles/files/nvim/lua/riceshower/plugins.lua").read_text()
assert nvim_plugins.count('"mikavilpas/yazi.nvim"') == 1, "Yazi Neovim plugin must be declared exactly once"
assert "open_for_directories = true" in nvim_plugins
assert "change_neovim_cwd_on_close = true" in nvim_plugins
assert "Yazi cwd" in nvim_plugins

mime_manifest = [item for item in dotfiles["files"] if item["target"] == ".config/mimeapps.list"]
assert len(mime_manifest) == 1, "system MIME defaults must be managed exactly once"
PY

for shell_config in "$root/dotfiles/files/shell/bashrc" "$root/dotfiles/files/shell/zshrc"; do
    test "$(grep -Fc 'function y()' "$shell_config")" -eq 1
    test "$(grep -Fc 'export EDITOR=nvim' "$shell_config")" -eq 1
    test "$(grep -Fc 'export VISUAL=nvim' "$shell_config")" -eq 1
    test "$(grep -Fc 'export SUDO_EDITOR=nvim' "$shell_config")" -eq 1
    if grep -Fq 'export TERMINAL=' "$shell_config"; then
        printf '%s\n' "shell config must not override the user terminal" >&2
        exit 1
    fi
    grep -Fq "command yazi \"\$@\" --cwd-file=\"\$tmp\"" "$shell_config"
    grep -Fq "builtin cd -- \"\$cwd\"" "$shell_config"
    grep -Fq "return \"\$yazi_status\"" "$shell_config"
done

plugins="$root/dotfiles/files/nvim/lua/riceshower/plugins.lua"
keymaps="$root/dotfiles/files/nvim/lua/riceshower/keymaps.lua"
grep -Fq 'mikavilpas/yazi.nvim' "$plugins"
grep -Fq 'open_for_directories = true' "$plugins"
grep -Fq 'change_neovim_cwd_on_close = true' "$plugins"
grep -Fq 'Yazi cwd' "$plugins"
grep -Fq '<leader>eo' "$keymaps"

printf '%s\n' "Yazi terminal, toolchain dependencies and desktop integration contract passed"
