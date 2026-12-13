#!/bin/sh
set -eu

ROOT="$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)"
INSTALL_SOURCE="$ROOT/src/commands/install.rs"
CONFIG_SOURCE="$ROOT/src/commands/config.rs"
DNS_SOURCE="$ROOT/src/dns.rs"
ZAPRET_SOURCE="$ROOT/src/zapret.rs"
WIZARD_SOURCE="$ROOT/src/commands/wizard.rs"

grep -Fq 'super::config::config_for_install(dotfiles_dir, false)?;' "$INSTALL_SOURCE" || {
    echo "FAIL: install must use resolver-preserving configuration" >&2
    exit 1
}

if grep -Fq 'super::config::config(dotfiles_dir, false)?;' "$INSTALL_SOURCE"; then
    echo "FAIL: install still applies default DNS before the selected DNS mode" >&2
    exit 1
fi

if grep -Fq 'dns::apply(' "$CONFIG_SOURCE"; then
    echo "FAIL: ordinary configuration must never write systemd-resolved settings" >&2
    exit 1
fi

if grep -Fq 'apply_default_dns' "$CONFIG_SOURCE"; then
    echo "FAIL: config path must not expose implicit default DNS mutation" >&2
    exit 1
fi

grep -Fq 'let network_defaults = [false, crate::zapret::is_installed()];' "$WIZARD_SOURCE" || {
    echo "FAIL: Cloudflare DoH must be opt-in and disabled by default" >&2
    exit 1
}

grep -Fq 'fn is_legacy_default_resolved_config' "$DNS_SOURCE" || {
    echo "FAIL: legacy RiceShower default DNS drop-ins need strict ownership recognition" >&2
    exit 1
}

if grep -Fq 'pub fn apply(runner: &dyn Runner' "$DNS_SOURCE"; then
    echo "FAIL: dns module must not expose an implicit default resolver writer" >&2
    exit 1
fi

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

if sed -n '/let mut declared = resolved.packages.clone();/,/declared.sort();/p' "$INSTALL_SOURCE" |
    grep -Eq 'dnscrypt-proxy|dnsmasq-base|systemd-resolved|nftables|libnetfilter-queue-dev'; then
    echo "FAIL: DNS and Zapret packages must not be installed in the early base package transaction" >&2
    exit 1
fi

if grep -Eq 'cloudflare_dns: crate::dns::is_installed\(\)|zapret2: crate::zapret::is_installed\(\)' "$ROOT/src/commands.rs"; then
    echo "FAIL: repair must not pass removed network flags through InstallOptions" >&2
    exit 1
fi

grep -Fq 'install_network_packages(distro, cloudflare_dns, zapret2, &sudo)?;' "$INSTALL_SOURCE" || {
    echo "FAIL: network dependencies must be installed in the final network stage" >&2
    exit 1
}

if ! grep -Fq '!newly_installed' "$INSTALL_SOURCE" ||
    ! grep -Fq 'package == "dnscrypt-proxy"' "$INSTALL_SOURCE"; then
    echo "FAIL: package-default DNSCrypt units installed by this run must not be treated as pre-existing" >&2
    exit 1
fi

if ! grep -Fq 'write_firewall_exclusions(runner)?;' "$ZAPRET_SOURCE" ||
    ! grep -Fq 'add_firewall_exclusions(runner, nft_table)?;' "$ZAPRET_SOURCE"; then
    echo "FAIL: Zapret2 must exclude DoH IPs from NFQUEUE at the firewall level, not only per desync profile" >&2
    exit 1
fi

dns_config_line=$(grep -n 'crate::dns::configure_cloudflare(' "$INSTALL_SOURCE" | tail -n 1 | cut -d: -f1)
zapret_install_line=$(grep -n 'crate::zapret::install(&sudo, dry_run)?;' "$INSTALL_SOURCE" | cut -d: -f1)
post_zapret_check_line=$(grep -n 'verify_dns_after_zapret(&sudo)?;' "$INSTALL_SOURCE" | cut -d: -f1)
test -n "$dns_config_line" && test -n "$zapret_install_line" && test -n "$post_zapret_check_line" &&
    test "$dns_config_line" -lt "$zapret_install_line" &&
    test "$post_zapret_check_line" -gt "$zapret_install_line" || {
    echo "FAIL: configure DNS before Zapret and verify DNS again after Zapret starts" >&2
    exit 1
}

grep -Fq '"disable", "--now", "riceshower-zapret2.service"' "$INSTALL_SOURCE" || {
    echo "FAIL: Zapret must be disabled automatically if it breaks DNS resolution" >&2
    exit 1
}

grep -Fq 'super::install::finish_network_features(distro, cloudflare_dns, zapret2, false)?;' "$WIZARD_SOURCE" || {
    echo "FAIL: wizard must apply optional DNS and Zapret after selected applications" >&2
    exit 1
}
app_install_line=$(grep -n 'apps::install(apps_dir, id, false' "$WIZARD_SOURCE" | cut -d: -f1)
network_install_line=$(grep -n 'finish_network_features(distro, cloudflare_dns, zapret2, false)' "$WIZARD_SOURCE" | cut -d: -f1)
test -n "$app_install_line" && test -n "$network_install_line" && test "$network_install_line" -gt "$app_install_line" || {
    echo "FAIL: DNS and Zapret must run after optional application installation" >&2
    exit 1
}

if sed -n '/pub fn uninstall(runner: &dyn Runner)/,/^#\[cfg(test)\]/p' "$DNS_SOURCE" |
    grep -Fq 'runner.run("systemctl", &["restart", "systemd-resolved.service"])'; then
    echo "FAIL: DNS uninstall must not unconditionally restart systemd-resolved" >&2
    exit 1
fi

echo "DNS install and migration regression tests passed"
