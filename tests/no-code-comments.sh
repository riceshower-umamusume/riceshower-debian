#!/bin/sh
set -eu

ROOT="$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)"
FAILED=0

check_file() {
    file="$1"
    case "$file" in
        *.rs)
            pattern='^[[:space:]]*(//|/\*|\*/|\*[[:space:]])'
            ;;
        *.sh|install.sh|scripts/riceshower-dns-egress|scripts/riceshower-dns-monitor|dotfiles/files/shell/*)
            pattern='(^|[[:space:]])#[^!]'
            ;;
        *.toml|*.yml|*.yaml)
            pattern='(^|[[:space:]])#'
            ;;
        *)
            return
            ;;
    esac
    matches="$(grep -nE "$pattern" "$file" || true)"
    if [ -n "$matches" ]; then
        printf '%s\n%s\n' "$file" "$matches" >&2
        FAILED=1
    fi
}

for directory in src tests scripts dotfiles/files manifest apps profiles .github; do
    if [ -d "$ROOT/$directory" ]; then
        while IFS= read -r file; do
            check_file "${file#"$ROOT"/}"
        done <<EOF
$(find "$ROOT/$directory" -type f)
EOF
    fi
done

check_file install.sh

if [ "$FAILED" -ne 0 ]; then
    printf '%s\n' "Code comments are forbidden." >&2
    exit 1
fi
