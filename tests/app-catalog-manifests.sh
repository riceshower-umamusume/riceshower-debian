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
        for key, commands in [("prepare_command", preparation), ("build_command", build), ("install_command", install)]:
            assert all(isinstance(command, str) and command.strip() for command in commands), f"{path.name}: {key} must contain non-empty shell commands"
PY
printf '%s\\n' 'App catalog TOML and source pin checks passed'
