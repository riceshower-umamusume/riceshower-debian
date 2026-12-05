#!/usr/bin/env python3
import os
import pathlib
import re
import stat
import tempfile

config_home = pathlib.Path(os.environ.get("XDG_CONFIG_HOME", pathlib.Path.home() / ".config"))
retroarch_dir = config_home / "retroarch"
cores_dir = retroarch_dir / "cores"
info_dir = retroarch_dir / "info"
config_file = retroarch_dir / "retroarch.cfg"

retroarch_dir.mkdir(parents=True, exist_ok=True)
cores_dir.mkdir(parents=True, exist_ok=True)
info_dir.mkdir(parents=True, exist_ok=True)

settings = {
    "libretro_directory": str(cores_dir),
    "libretro_info_path": str(info_dir),
    "menu_show_online_updater": "true",
    "menu_show_core_updater": "true",
}

try:
    original = config_file.read_text(encoding="utf-8")
except FileNotFoundError:
    original = ""

lines = original.splitlines()
updated = []
seen = set()
for line in lines:
    match = re.match(r"^\s*([A-Za-z0-9_]+)\s*=", line)
    key = match.group(1) if match else None
    if key in settings:
        if key not in seen:
            updated.append(f'{key} = "{settings[key]}"')
            seen.add(key)
        continue
    updated.append(line)

for key, value in settings.items():
    if key not in seen:
        updated.append(f'{key} = "{value}"')

mode = stat.S_IMODE(config_file.stat().st_mode) if config_file.exists() else 0o600
fd, temporary = tempfile.mkstemp(prefix=".retroarch.cfg.", dir=retroarch_dir)
try:
    with os.fdopen(fd, "w", encoding="utf-8") as stream:
        stream.write("\n".join(updated).rstrip() + "\n")
        stream.flush()
        os.fsync(stream.fileno())
    os.chmod(temporary, mode)
    os.replace(temporary, config_file)
except BaseException:
    try:
        os.unlink(temporary)
    except FileNotFoundError:
        pass
    raise

print(f"RetroArch core downloads enabled; cores will be stored in {cores_dir}")
