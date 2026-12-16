#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
python3 - "$root/apps" <<'PY'
import pathlib
import re
import sys
import tomllib

directory = pathlib.Path(sys.argv[1])
seen = set()
for path in sorted(directory.glob("*.toml")):
    app = tomllib.loads(path.read_text(encoding="utf-8"))
    app_id = app["id"]
    assert app_id not in seen, f"duplicate app id: {app_id}"
    seen.add(app_id)
    if app["kind"] == "source":
        assert re.fullmatch(r"[0-9a-f]{40}", app.get("git_commit", "")), f"{path.name}: source app must use a full commit SHA"
        assert app.get("source_url", "").startswith("https://"), f"{path.name}: source URL must use HTTPS"
        preparation = app.get("prepare_command", [])
        build = app.get("build_command", [])
        install = app.get("install_command", [])
        assert preparation or build, f"{path.name}: source app must define preparation or build commands"
        assert install, f"{path.name}: source app must define install commands"
        assert not any("apt-get install" in command for command in build), f"{path.name}: host package setup must live in prepare_command, not the cached build"
        for key, commands in [
            ("prepare_command", preparation),
            ("build_command", build),
            ("cleanup_command", app.get("cleanup_command", [])),
            ("install_command", install),
            ("post_install_command", app.get("post_install_command", [])),
        ]:
            assert all(isinstance(command, str) and command.strip() for command in commands), f"{path.name}: {key} must contain non-empty shell commands"

required_apps = {"localsend", "spotify", "obs-studio", "telegram", "keepass", "retroarch", "vscode", "obsidian"}
missing = required_apps - seen
assert not missing, f"missing requested applications: {sorted(missing)}"

gh_cli = tomllib.loads((directory / "gh-cli.toml").read_text(encoding="utf-8"))
gh_prepare = "\n".join(gh_cli.get("prepare_command", []))
gh_build = "\n".join(gh_cli.get("build_command", []))
assert 'build_root="$HOME/.cache/noctalia-setup"' in gh_prepare, "gh-cli must prepare RiceShower-managed build cache roots"
assert gh_cli.get("min_build_space_gib") == 6 and gh_cli.get("min_build_inodes") == 20000, "gh-cli must use the larger Go build storage reserve"
assert all(path in gh_build for path in [
    "$HOME/.cache/noctalia-setup/tmp/gh-cli",
    "$HOME/.cache/noctalia-setup/go-build/gh-cli",
    "$HOME/.cache/noctalia-setup/go-mod/gh-cli",
]), "gh-cli must isolate temporary files and Go caches under the user's cache filesystem"
assert "GOFLAGS=-p=8" in gh_build and "GOMAXPROCS=8" in gh_build, "gh-cli must use eight parallel Go build jobs"
assert "go test -p 8 ./..." in gh_build, "gh-cli must run tests with eight parallel jobs"

for app_id, cleanup_path in {
    "fcitx5-lotus": "{source}/build",
    "gh-cli": "go-build/gh-cli",
    "neohtop": "src-tauri/target",
    "llama-cpp": "/build",
    "opencode-desktop": "packages/desktop/dist",
    "deepseek-harness-desktop": "apps/desktop/dist",
}.items():
    cleanup = "\\n".join(tomllib.loads((directory / f"{app_id}.toml").read_text(encoding="utf-8")).get("cleanup_command", []))
    assert cleanup_path in cleanup, f"{app_id} must declare cleanup for its own partial build outputs"

luna = tomllib.loads((directory / "luna-translator.toml").read_text(encoding="utf-8"))
assert luna.get("install_requires_build") is True and luna.get("min_build_space_gib") == 10, "Luna Docker image build must preflight its Docker storage filesystem"

harness = tomllib.loads((directory / "harness2.toml").read_text(encoding="utf-8"))
assert harness.get("install_requires_build") is True, "Harness2 builds from source during uv tool install"
assert "UV_CACHE_DIR" in "\\n".join(harness.get("install_command", [])), "Harness2 must keep its uv build cache in RiceShower's managed cache"

keepass = tomllib.loads((directory / "keepass.toml").read_text(encoding="utf-8"))
assert keepass["packages"] == ["mono-complete", "libgdiplus"], "KeePass must use Mono, not the uninstallable Debian keepass2 package"
assert keepass.get("post_install_command") and any("install-keepass.py" in command for command in keepass["post_install_command"]), "KeePass must install the official upstream portable release"
assert keepass["name"] == "KeePass 2" and "keepassxc" not in " ".join(keepass["packages"]).lower() and "keepass2" not in " ".join(keepass["packages"]).lower(), "KeePassXC must never be substituted for original KeePass"
import subprocess
keepass_check = subprocess.run(
    [sys.executable, str(directory.parent / "scripts" / "install-keepass.py"), "--check"],
    check=True,
    capture_output=True,
    text=True,
)
assert "49b008e4ca9e9db9cb22e1173ec0f7676235b5309d7b47213cf81010cd1bbeed" in keepass_check.stdout

retroarch = tomllib.loads((directory / "retroarch.toml").read_text(encoding="utf-8"))
assert retroarch["kind"] == "apt", "RetroArch must use the Debian build so core downloader configuration can be applied"
assert retroarch.get("post_install_command"), "RetroArch must configure writable core paths and enable the core downloader"
assert any("enable-retroarch-core-downloads.py" in command for command in retroarch["post_install_command"]), "RetroArch configuration helper must run after install"
retroarch_helper = (directory.parent / "scripts" / "enable-retroarch-core-downloads.py").read_text(encoding="utf-8")
assert '"menu_show_core_updater": "true"' in retroarch_helper, "RetroArch core updater must be enabled"
assert '"menu_show_online_updater": "true"' in retroarch_helper, "RetroArch Online Updater must be enabled"
assert '"libretro_directory": str(cores_dir)' in retroarch_helper, "RetroArch cores must use a user-writable directory"

spotify = tomllib.loads((directory / "spotify.toml").read_text(encoding="utf-8"))
assert spotify["kind"] == "apt" and spotify["packages_by_arch"]["amd64"] == ["spotify-client"]
assert spotify["apt_key_fingerprint"] == "E1096BCBFF6D418796DE78515384CE82BA52C83A"

vscode = tomllib.loads((directory / "vscode.toml").read_text(encoding="utf-8"))
assert vscode["kind"] == "apt" and vscode["packages"] == ["code"]
assert vscode["apt_key_fingerprint"] == "BC528686B50D79E339D3721CEB3E94ADBE1229CF"

assert tomllib.loads((directory / "obsidian.toml").read_text(encoding="utf-8"))["flatpak_ref"] == "md.obsidian.Obsidian"
assert tomllib.loads((directory / "localsend.toml").read_text(encoding="utf-8"))["flatpak_ref"] == "org.localsend.localsend_app"
assert tomllib.loads((directory / "telegram.toml").read_text(encoding="utf-8"))["flatpak_ref"] == "org.telegram.desktop"
assert tomllib.loads((directory / "obs-studio.toml").read_text(encoding="utf-8"))["packages"] == ["obs-studio", "obs-plugins"]

for app_id in required_apps:
    manifest = tomllib.loads((directory / f"{app_id}.toml").read_text(encoding="utf-8"))
    assert manifest.get("verify_command"), f"{app_id} must declare an executable verification command"
    assert all(isinstance(command, str) and command.strip() for command in manifest.get("post_install_command", [])), f"{app_id} has an empty post-install command"
PY
printf '%s\\n' 'App catalog TOML and source pin checks passed'
