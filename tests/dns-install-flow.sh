#!/bin/sh
set -eu

ROOT="$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)"
INSTALL_SOURCE="$ROOT/src/commands/install.rs"
CONFIG_SOURCE="$ROOT/src/commands/config.rs"
DNS_SOURCE="$ROOT/src/dns.rs"

grep -Fq 'super::config::config_for_install(dotfiles_dir, false, !options.cloudflare_dns)?;' "$INSTALL_SOURCE" || {
    echo "FAIL: Cloudflare DoH installs must skip the default resolver drop-in" >&2
    exit 1
}

if grep -Fq 'super::config::config(dotfiles_dir, false)?;' "$INSTALL_SOURCE"; then
    echo "FAIL: install still applies default DNS before the selected DNS mode" >&2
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

grep -Fq 'fn is_legacy_default_resolved_config' "$DNS_SOURCE" || {
    echo "FAIL: legacy RiceShower default DNS drop-ins need strict ownership recognition" >&2
    exit 1
}

grep -Fq 'should_manage_default_dns_dropin(current.as_deref())' "$DNS_SOURCE" || {
    echo "FAIL: default DNS apply must preserve unmanaged resolver drop-ins" >&2
    exit 1
}

grep -Fq 'fn is_valid_resolved_dropin_backup' "$DNS_SOURCE" || {
    echo "FAIL: persisted DNS drop-in backups need path validation" >&2
    exit 1
}

grep -Fq 'resolved_dropin_backup=' "$DNS_SOURCE" || {
    echo "FAIL: DNS state must retain the previous resolver drop-in backup" >&2
    exit 1
}

grep -Fq 'restore_resolved_dropin_backup' "$DNS_SOURCE" || {
    echo "FAIL: DNS uninstall must restore the previous managed resolver drop-in" >&2
    exit 1
}

echo "DNS install and migration regression tests passed"
