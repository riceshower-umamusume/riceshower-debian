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
        assert app.get("build_command"), f"{path.name}: source app must define build commands"
PY
printf '%s\\n' 'App catalog TOML and source pin checks passed'
