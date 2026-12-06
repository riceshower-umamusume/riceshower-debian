#!/bin/sh
set -eu

ROOT="$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)"
INSTALL_SOURCE="$ROOT/src/commands/install.rs"
CONFIG_SOURCE="$ROOT/src/commands/config.rs"

grep -Fq 'super::config::config_for_install(dotfiles_dir, false, options.cloudflare_dns)?;' "$INSTALL_SOURCE" || {
    echo "FAIL: install must pass the Cloudflare DNS selection into config" >&2
    exit 1
}

if grep -Fq 'super::config::config(dotfiles_dir, false)?;' "$INSTALL_SOURCE"; then
    echo "FAIL: install still applies plain DNS before the selected DNS mode" >&2
    exit 1
fi

grep -Fq 'if apply_default_dns {' "$CONFIG_SOURCE" || {
    echo "FAIL: config must conditionally apply the plain DNS drop-in" >&2
    exit 1
}

grep -Fq 'dns::apply(&sudo, dry_run)?;' "$CONFIG_SOURCE" || {
    echo "FAIL: default DNS configuration must remain available outside Cloudflare mode" >&2
    exit 1
}

echo "DNS install flow regression tests passed"
