#!/bin/sh
set -eu

CONFIG="dotfiles/files/umbriel/config.toml"
[ -f "$CONFIG" ] || {
    echo "missing Umbriel config: $CONFIG" >&2
    exit 1
}

python3 - "$CONFIG" <<'PY'
import sys
import tomllib

path = sys.argv[1]
with open(path, "rb") as stream:
    config = tomllib.load(stream)

keys = config.get("keybinds", {})
expected = {
    "Alt+Tab": "spawn noctalia msg window-switcher hold",
    "Alt+Shift+Tab": "spawn noctalia msg window-switcher hold reverse",
    "Alt+F4": {"action": "window-close", "repeat": False},
    "Mod+S": "spawn noctalia msg panel-toggle control-center",
    "Mod+Shift+Comma": "spawn noctalia msg settings-toggle",
    "Mod+V": "spawn noctalia msg panel-toggle clipboard",
    "Mod+Shift+W": "spawn noctalia msg panel-toggle wallpaper",
    "Mod+Shift+L": "spawn noctalia msg session lock",
    "Mod+Shift+A": "spawn noctalia msg screenshot-annotate",
    "Mod+Ctrl+A": "spawn noctalia msg annotate",
    "Print": "spawn noctalia msg screenshot-region",
}
for chord, action in expected.items():
    actual = keys.get(chord)
    if actual != action:
        raise SystemExit(f"{path}: expected {chord} = {action!r}, got {actual!r}")

preserved = {
    "Mod": "spawn noctalia msg panel-toggle launcher",
    "Mod+Return": {"action": "spawn kitty", "repeat": False},
    "Mod+Q": {"action": "window-close", "repeat": False},
    "Mod+P": {"action": "window-toggle-pinned", "repeat": False},
    "Mod+W": {"action": "column-toggle-tabbed", "repeat": False},
    "Mod+Space": "scratchpad-toggle",
    "Mod+1": "workspace-switch 1",
    "Mod+Shift+1": "window-move-to-workspace 1",
}
for chord, action in preserved.items():
    if keys.get(chord) != action:
        raise SystemExit(f"{path}: existing binding changed unexpectedly: {chord}")

print("Umbriel/Noctalia keybind regression checks passed")
PY
