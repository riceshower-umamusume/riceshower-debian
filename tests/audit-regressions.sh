#!/bin/sh
set -eu

fail() {
    printf 'audit regression: %s\n' "$*" >&2
    exit 1
}

grep -Fq "if [[ -n \$CARGO && -f \"\$ROOT/Cargo.toml\" ]]" install.sh ||
    fail "release installs must not invoke Cargo when the source manifest is absent"
grep -Fq "BINARY=\"\$ROOT/noctalia-setup\"" install.sh ||
    fail "release installer must execute the binary at the archive root"
grep -Fq 'cp -r profiles dist/' .github/workflows/release.yml ||
    fail "release archive must include profiles/"
grep -Fq 'cp -r scripts dist/' .github/workflows/release.yml ||
    fail "release archive must include scripts/"
if grep -Fq '"libwlroots-0.20-dev",' profiles/gaming.toml; then
    fail "gaming profile requests wlroots 0.20 headers unavailable on Debian 13; this dependency is built privately"
fi
if grep -Fq 'manifest.save_lock' src/commands/update.rs; then
    fail "update must not persist a new lockfile before source deployment succeeds"
fi
grep -Fq 'latest,' src/commands.rs ||
    fail "update command must pass latest mode into the transactional install plan"
grep -Fq 'gpu_packages_for_devices(&hardware.gpu_devices)' src/commands/install.rs ||
    fail "install must use driver packages from every detected GPU"
grep -Fq 'grub_target_for(architecture.stdout.trim(), uefi)' src/boot.rs ||
    fail "GRUB target must be selected for the detected Debian architecture"
awk '
    index($0, "pub(super) fn install_plan") { in_plan = 1 }
    in_plan && /if !options.yes/ { confirmation = NR }
    in_plan && index($0, "system::prepare(&profiles, &sudo, false)") { prepare = NR; exit }
    END { if (!confirmation || !prepare || confirmation > prepare) exit 1 }
' src/commands/install.rs ||
    fail "install must require confirmation before changing APT sources or architectures"
if ! sed -n '/fn install_appimage(/,/^fn install_upstream_installer/p' src/apps.rs |
    grep -Fq 'fs::rename(&temporary, &dest)'; then
    fail "generic AppImage upgrades must verify a temporary download before replacing the working install"
fi

printf 'release and Debian profile regression checks passed\n'
