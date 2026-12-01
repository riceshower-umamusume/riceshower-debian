# Code audit — RiceShower Debian installer

Audit date: 2026-12-01  
Scope: Rust application, shell installers, manifests, package-manager integrations, DNS/boot configuration, tests, and GitHub Actions.  
Base reviewed: `main` at `c404441b89c39511c329f34dc8eb692f9934e7cd`; hardening work is tracked in PR #6.

## Audit approach

This is a source-code review backed by automated CI. It is not a claim that every install path has been accepted on physical Debian hardware.

The codebase has a useful separation between CLI/commands, manifest and dependency planning, source acquisition, build/staging, deployment, system integration, and package managers. Source components are resolved to immutable commits; staged artifacts have inventories and hashes; deploy state is tracked separately from user dotfiles.

## Findings and changes in PR #6

1. **UEFI ESP validation — fixed.** Before running GRUB, the installer now requires the configured EFI path to be an exact mountpoint according to `findmnt --mountpoint`, with a `/dev` block-device source and a FAT filesystem. A directory existing at `/boot/efi` is no longer treated as proof that an ESP is mounted.
2. **Unsolicited public-IP lookup — fixed.** Wizard startup no longer calls `curl https://api.ipify.org`; the WAN row was removed from the system overview.
3. **Deploy rollback — improved.** Rollback now removes newly deployed files and newly created empty directories in reverse order. Rollback errors are surfaced in the returned error rather than silently ignored. Existing directories are not removed.
4. **Hybrid/multi-GPU package selection — fixed.** Recommended driver packages are combined across all detected GPUs and deduplicated instead of using only the first recognized GPU vendor.

## Verification

Latest checked workflow for PR #6, commit `e66d9bb31f7600257345bd38d0f663af694a6f2c`:

- `cargo fmt --all -- --check`: passed.
- `cargo check --all-targets`: passed.
- `cargo clippy --all-targets -- -D warnings`: passed.
- `cargo test --all`: 126 passed, 0 failed.
- `cargo build --release`: passed.
- `./install.sh list-components`: passed.
- Shell job, including ShellCheck, DNS shell tests, and TwinDesk installer dry-run: passed.
- Debian 13 / Testing / Sid matrix: still running at the time of this audit update; do not interpret the partial result as a complete matrix pass.

The regression tests were added before their implementations. CI first showed the expected failures for the missing EFI validator, the extra `curl` invocation, and the undeleted deploy directory. The multi-GPU regression test is included in the 126-test passing suite.

## Runtime validation still required

- No screenshot was captured from a real interactive Debian TTY after the Wizard overview changed. The available environment has no attached terminal session; CI does not render or screenshot the TUI.
- Kiri Lite installation and its systemd service have not been runtime-tested on a Debian host.
- Zram behavior has not been accepted after reboot on a real Debian host/VM.
- TwinDesk Full KVM has only a CI dry-run; a real source build, package installation, and service setup on Debian Sid amd64 remain unverified.
- Greeter/login, GPU driver selection, and multi-GPU behavior still need VM or hardware acceptance tests.

## Remaining engineering risks

- The recommended GPU packages are vendor-level defaults. Hybrid systems with unusual PRIME/offload, proprietary-driver, or firmware requirements still need hardware-specific acceptance.
- The installer performs privileged system changes. Continue to keep destructive operations behind explicit confirmation and test rollback paths with injected failures.
- DNS, bootloader, greetd, and display-server changes can only be fully validated with integration tests that exercise actual systemd, mounts, firmware mode, seats, and graphics devices.
- Do not treat dry-run output, package-index availability, or a green Rust build as proof of a successful end-to-end desktop installation.
