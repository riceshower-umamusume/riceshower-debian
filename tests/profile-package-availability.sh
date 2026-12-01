#!/bin/sh
set -eu

missing=0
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
done | sort -u | while IFS= read -r package; do
    package_name=${package%%:*}
    if ! apt-cache show "$package_name" >/dev/null 2>&1; then
        printf 'profile package unavailable in this Debian suite: %s\n' "$package" >&2
        exit 1
    fi
done

printf 'Debian profile package availability passed\n'
