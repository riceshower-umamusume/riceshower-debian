#!/bin/sh
set -eu

distro_manifest=${1:-debian-stable}
manifest_file="manifest/distros/$distro_manifest.toml"
[ -f "$manifest_file" ] || {
    printf 'unknown distro manifest: %s\n' "$manifest_file" >&2
    exit 1
}

{
    for profile in profiles/base.toml profiles/gaming.toml profiles/terminal.toml; do
        awk '
            /^packages = \[/ { in_packages = 1; next }
            in_packages && /^\]/ { in_packages = 0; next }
            in_packages {
                gsub(/[",]/, "")
                gsub(/^[[:space:]]+|[[:space:]]+$/, "")
                if (length($0) > 0) print $0
            }
        ' "$profile"
    done
    awk '
        /^private_build_packages = \[/ {
            sub(/^[^=]*=/, "")
            if ($0 ~ /\]/) {
                gsub(/[\[\]",]/, "")
                count = split($0, values, /[[:space:]]+/)
                for (i = 1; i <= count; i++) {
                    if (values[i] != "") print values[i]
                }
                in_packages = 0
            } else {
                in_packages = 1
            }
            next
        }
        in_packages && /^\]/ { in_packages = 0; next }
        in_packages {
            gsub(/[",]/, "")
            gsub(/^[[:space:]]+|[[:space:]]+$/, "")
            if (length($0) > 0) print $0
        }
        /^\[package_map\]/ { in_map = 1; next }
        /^\[/ && $0 != "[package_map]" { in_map = 0 }
        in_map && /=/ {
            sub(/^[^=]*=/, "")
            gsub(/["[:space:]]/, "")
            if (length($0) > 0) print $0
        }
    ' "$manifest_file"
} | sort -u | while IFS= read -r package; do
    if ! apt-cache show "$package" >/dev/null 2>&1; then
        printf 'package unavailable for %s: %s\n' "$distro_manifest" "$package" >&2
        exit 1
    fi
done

printf 'Debian package availability passed for %s\n' "$distro_manifest"
