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
tmp_bundle=$(mktemp -d)
trap 'rm -rf "$tmp_bundle"' EXIT HUP INT TERM
cp install.sh "$tmp_bundle/install.sh"
mkdir -p "$tmp_bundle/manifest" "$tmp_bundle/dotfiles" "$tmp_bundle/profiles" "$tmp_bundle/apps"
cat > "$tmp_bundle/noctalia-setup" <<'STUB'
#!/bin/sh
printf 'bundled release binary invoked\n'
STUB
chmod +x "$tmp_bundle/noctalia-setup"
bundle_output=$(CARGO=/nonexistent "$tmp_bundle/install.sh" list-components)
printf '%s\n' "$bundle_output" | grep -Fq 'bundled release binary invoked' ||
    fail "release installer did not execute the archive-root binary"
if grep -Fq '"libwlroots-0.20-dev",' profiles/gaming.toml; then
    fail "gaming profile requests wlroots 0.20 headers unavailable on Debian 13; this dependency is built privately"
fi
if grep -Fq 'manifest.save_lock' src/commands/update.rs; then
    fail "update must not persist a new lockfile before source deployment succeeds"
fi
grep -Fq 'latest,' src/commands.rs ||
    fail "update command must pass latest mode into the transactional install plan"
grep -Fq 'declared.extend(gpu_packages_for_devices(&detected_hardware.gpu_devices))' src/commands/install.rs ||
    fail "install must include driver packages from every detected GPU in the single package plan"
grep -Fq 'recommended_packages_for_devices(devices)' src/hardware.rs ||
    fail "GPU package resolver must handle all detected devices"
grep -Fq 'grub_target_for(architecture.stdout.trim(), uefi)' src/boot.rs ||
    fail "GRUB target must be selected for the detected Debian architecture"
if ! sed -n '/fn install_appimage(/,/^fn install_upstream_installer/p' src/apps.rs |
    grep -Fq 'fs::rename(&temporary, &dest)'; then
    fail "generic AppImage upgrades must verify a temporary download before replacing the working install"
fi

printf 'release and Debian profile regression checks passed\n'
