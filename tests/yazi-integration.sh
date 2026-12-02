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
assert {"file", "ffmpeg", "7zip", "jq", "poppler-utils", "xdg-utils"} <= set(profile["packages"])

manifest = tomllib.loads((root / "manifest/tools/yazi.toml").read_text())
assert manifest["repo"] == "https://github.com/sxyazi/yazi"
assert manifest["build_system"] == "cargo"
assert set(manifest["cargo_packages"]) == {"yazi-fm", "yazi-cli"}
assert set(manifest["artifacts"]) == {"bin/yazi", "bin/ya"}
assert len(manifest["ref"]) == 40

dotfiles = tomllib.loads((root / "dotfiles/manifest.toml").read_text())
assert any(
    item["source"] == "yazi/yazi.toml"
    and item["target"] == ".config/yazi/yazi.toml"
    for item in dotfiles["files"]
), "Yazi config is not managed by the dotfiles manifest"
yazi = tomllib.loads((root / "dotfiles/files/yazi/yazi.toml").read_text())
assert yazi["mgr"]["show_hidden"] is True
assert yazi["opener"]["edit"][0]["run"] == "$EDITOR %s"
assert yazi["open"]["prepend_rules"][0]["mime"] == "text/*"
PY

for shell_config in "$root/dotfiles/files/shell/bashrc" "$root/dotfiles/files/shell/zshrc"; do
    grep -Fq 'function y()' "$shell_config"
    grep -Fq "command yazi \"\$@\" --cwd-file=\"\$tmp\"" "$shell_config"
    grep -Fq "builtin cd -- \"\$cwd\"" "$shell_config"
    grep -Fq "return \"\$status\"" "$shell_config"
done

plugins="$root/dotfiles/files/nvim/lua/riceshower/plugins.lua"
keymaps="$root/dotfiles/files/nvim/lua/riceshower/keymaps.lua"
grep -Fq 'mikavilpas/yazi.nvim' "$plugins"
grep -Fq 'open_for_directories = true' "$plugins"
grep -Fq 'change_neovim_cwd_on_close = true' "$plugins"
grep -Fq 'Yazi cwd' "$plugins"
grep -Fq '<leader>eo' "$keymaps"

printf '%s\n' "Yazi terminal, shell and Neovim integration contract passed"
