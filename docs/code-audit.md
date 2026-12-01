# Code audit — RiceShower Debian installer

Audit date: 2026-12-01  
Scope: Rust application, shell installers, manifests, package-manager integrations, DNS/boot configuration, tests, and GitHub Actions.  
Base reviewed: `main` at `c404441b89c39511c329f34dc8eb692f9934e7cd`; hardening work is tracked in PR #6.

## Audit approach

This is a source-code review backed by automated CI. It is not a claim that every install path has been accepted on physical Debian hardware.

The codebase separates CLI/commands, manifest and dependency planning, source acquisition, build/staging, deployment, system integration, and package managers. Source components are resolved to immutable commits; staged artifacts have inventories and hashes; deploy state is tracked separately from user dotfiles.

## Findings and changes in PR #6

1. **UEFI ESP validation — fixed.** GRUB setup requires the configured EFI path to be an exact mountpoint according to `findmnt --mountpoint`, with a `/dev` source, a FAT filesystem, and a partition type matching the GPT EFI System Partition GUID or MBR type `0xef`. A directory that merely exists at `/boot/efi` is not accepted.
2. **GRUB target validation — fixed.** The selected target must be an absolute `/dev` device and `lsblk` must identify it as a whole disk. Partitions and regular-file paths are rejected before bootloader installation.
3. **Deploy rollback — hardened.** Rollback tracks implicit parent directories created for staged files and the installer-state directory. The state file itself is registered before writing; partial state files are removed on failure, and a prior state file is backed up and restored if replacement fails. Rollback errors are returned with the original failure.
4. **Unsolicited public-IP lookup — fixed.** Wizard startup no longer calls `curl https://api.ipify.org`; the WAN row was removed from the system overview.
5. **Hybrid/multi-GPU package selection — fixed.** Recommended driver packages are combined across all detected GPUs and deduplicated instead of using only the first recognized GPU vendor.
6. **Comment-free code policy — enforced.** Existing comments and doc comments were removed from source code, shell scripts, tests, and managed configuration files. `AGENTS.md` and `CONTRIBUTING.md` prohibit adding line, inline, block, or documentation comments. `tests/no-code-comments.sh` is part of CI and checks comment syntax in Rust, shell, TOML, and YAML files. Required interpreter shebangs are retained. CLI descriptions formerly supplied by Rust doc comments now use Clap attributes, with a regression test protecting `--help` output.

## Verification

Workflow #599 for PR #6, commit `586736f4bd2ca6c0a3cc97ec74b25c2021587764`:

- `cargo fmt --all -- --check`: passed.
- `cargo check --all-targets`: passed.
- `cargo clippy --all-targets -- -D warnings`: passed.
- `cargo test --all`: 135 passed, 0 failed.
- `cargo build --release`: passed.
- Shell job, including the no-code-comments gate, ShellCheck, DNS shell tests, and TwinDesk installer dry-run: passed.
- Debian 13 and Debian Testing matrix jobs: passed.
- Debian Sid matrix job: still running at the time of this update; do not interpret this partial result as a complete matrix pass.

The new regression tests were added before their implementations. CI reproduced the expected failures for the missing whole-disk validator, FAT partitions without ESP type, partial installer-state writes, and lost CLI help text. The fixes were then applied and verified by the Rust test suite.

## Runtime validation still required

- No screenshot was captured from a real interactive Debian TTY after the Wizard overview changed. The available environment has no attached terminal session; CI does not render or screenshot the TUI.
- Kiri Lite installation and its systemd service have not been runtime-tested on a Debian host.
- Zram behavior has not been accepted after reboot on a real Debian host/VM.
- TwinDesk Full KVM has only a CI dry-run; a real source build, package installation, and service setup on Debian Sid amd64 remain unverified.
- GRUB BIOS/UEFI boot, Noctalia Greeter login/reboot, GPU driver selection, and multi-GPU behavior still need VM or hardware acceptance tests.

## Remaining engineering risks

- Recommended GPU packages are vendor-level defaults. Hybrid systems with unusual PRIME/offload, proprietary-driver, or firmware requirements still need hardware-specific acceptance.
- The installer performs privileged system changes. Continue to keep destructive operations behind explicit confirmation and test rollback paths with injected failures.
- DNS, bootloader, greetd, and display-server changes can only be fully validated with integration tests that exercise actual systemd, mounts, firmware mode, seats, and graphics devices.
- Do not treat dry-run output, package-index availability, or a green Rust build as proof of a successful end-to-end desktop installation.
