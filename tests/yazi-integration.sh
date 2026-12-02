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
required = {"yazi-fm", "yazi-cli"}
assert required <= tools, f"terminal profile is missing Yazi source tools: {sorted(required - tools)}"

expected = {
    "yazi-fm": ("yazi-fm", "bin/yazi"),
    "yazi-cli": ("yazi-cli", "bin/ya"),
}
for tool_id, (cargo_path, artifact) in expected.items():
    path = root / f"manifest/tools/{tool_id}.toml"
    manifest = tomllib.loads(path.read_text())
    assert manifest["repo"] == "https://github.com/sxyazi/yazi", tool_id
    assert manifest["build_system"] == "cargo", tool_id
    assert manifest["cargo_path"] == cargo_path, tool_id
    assert artifact in manifest["artifacts"], tool_id
    assert len(manifest["ref"]) == 40, tool_id

dotfiles = tomllib.loads((root / "dotfiles/manifest.toml").read_text())
assert any(
    item["source"] == "yazi/yazi.toml"
    and item["target"] == ".config/yazi/yazi.toml"
    for item in dotfiles["files"]
), "Yazi config is not managed by the dotfiles manifest"
PY

for shell_config in "$root/dotfiles/files/shell/bashrc" "$root/dotfiles/files/shell/zshrc"; do
    grep -Fq 'function y()' "$shell_config"
    grep -Fq 'command yazi "$@" --cwd-file="$tmp"' "$shell_config"
    grep -Fq 'builtin cd -- "$cwd"' "$shell_config"
done

plugins="$root/dotfiles/files/nvim/lua/riceshower/plugins.lua"
keymaps="$root/dotfiles/files/nvim/lua/riceshower/keymaps.lua"
grep -Fq 'mikavilpas/yazi.nvim' "$plugins"
grep -Fq 'open_for_directories = true' "$plugins"
grep -Fq 'change_neovim_cwd_on_close = true' "$plugins"
grep -Fq 'Yazi cwd' "$plugins"
grep -Fq '<leader>eo' "$keymaps"

test -f "$root/dotfiles/files/yazi/yazi.toml"
grep -Fq 'show_hidden = true' "$root/dotfiles/files/yazi/yazi.toml"
printf '%s\n' "Yazi terminal, shell and Neovim integration contract passed"
