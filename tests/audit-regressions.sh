#!/bin/sh
set -eu

fail() {
    printf 'audit regression: %s\n' "$*" >&2
    exit 1
}

grep -Fq 'if [[ -f "$ROOT/Cargo.toml" ]]' install.sh ||
    fail "release installs must not invoke Cargo when the source manifest is absent"
grep -Fq 'cp -r profiles dist/' .github/workflows/release.yml ||
    fail "release archive must include profiles/"
grep -Fq 'cp -r scripts dist/' .github/workflows/release.yml ||
    fail "release archive must include scripts/"
if grep -Fq '"libwlroots-0.20-dev",' profiles/gaming.toml; then
    fail "gaming profile requests wlroots 0.20 headers unavailable on Debian 13; this dependency is built privately"
fi

printf 'release and Debian profile regression checks passed\n'
