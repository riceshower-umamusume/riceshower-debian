#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
mkdir -p "$tmp/config/retroarch"
cat > "$tmp/config/retroarch/retroarch.cfg" <<'EOF'
video_driver = "gl"
menu_show_core_updater = "false"
menu_show_core_updater = "false"
EOF
HOME="$tmp/home" XDG_CONFIG_HOME="$tmp/config" python3 "$root/scripts/enable-retroarch-core-downloads.py"
config="$tmp/config/retroarch/retroarch.cfg"
grep -Fx 'video_driver = "gl"' "$config"
grep -Fx 'menu_show_core_updater = "true"' "$config"
grep -Fx 'menu_show_online_updater = "true"' "$config"
grep -Fx "libretro_directory = \"$tmp/config/retroarch/cores\"" "$config"
grep -Fx "libretro_info_path = \"$tmp/config/retroarch/info\"" "$config"
[ "$(grep -c '^menu_show_core_updater =' "$config")" -eq 1 ]
HOME="$tmp/home" XDG_CONFIG_HOME="$tmp/config" python3 "$root/scripts/enable-retroarch-core-downloads.py"
[ "$(grep -c '^menu_show_core_updater =' "$config")" -eq 1 ]
[ -d "$tmp/config/retroarch/cores" ]
[ -d "$tmp/config/retroarch/info" ]
printf '%s\n' 'RetroArch writable core downloader configuration passed'
