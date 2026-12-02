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

## Follow-up audit — 2026-12-01

Reviewed the current `main` at `485cea097125bed3013bb9268142cbc1ac4a66c8`. The follow-up includes the app catalog, Wizard execution order, TUI step indicator, Neovim configuration, shell installers, DNS tests and the active GitHub Actions matrix.

### New integration findings

1. **GitHub CLI — added.** `apps/gh-cli.toml` installs Debian's `gh` package using the configured Debian repositories. It does not add the upstream GitHub APT source. The app declares `gh --version` as its post-install verification command.
2. **Cloudflare `cf` CLI — added.** `apps/cloudflare-cli.toml` uses the official npm package named `cf`, not Wrangler or cloudflared. The installer requires Node.js 22+, checks Node/npm versions, installs to the current user's `~/.local` prefix, and runs the installed `cf --version`. It neither authenticates nor writes credentials.
3. **Wizard install order — fixed.** Base package-manager/toolchain installation now happens before optional applications, so selecting the npm-based Cloudflare CLI on a fresh install does not race the Node/npm setup.
4. **Wizard progress — fixed.** The progress indicator now reflects all five actual selection steps. Regression tests cover each step.
5. **Neovim combo — smoke-tested.** The configuration is RiceShower-managed Lua with lazy.nvim as the plugin manager, not LazyVim. The headless test validates the plugin spec, Treesitter branch selection, Mason/LSP dependencies, mappings/options and both legacy and native LSP setup paths. Debian 13 exercised Neovim 0.10; Debian Testing and Sid exercised Neovim 0.12. The Neovim 0.11 compatibility branch is covered by version-gated assertions in the test code, but was not independently exercised by this Debian matrix.
6. **Kiri Lite — source path checked.** The installer invokes the official Kiri installer with `KIRI_LITE=1`; this is the engine-only path and does not restore the removed Distrobox/Podman package-manager choices.

### CI evidence for this revision

GitHub Actions run [#46672612975](https://github.com/riceshower-umamusume/riceshower-debian/actions/runs/46672612975), commit `485cea097125bed3013bb9268142cbc1ac4a66c8`, completed successfully:

- Rust job: formatting check, all-target check, Clippy with warnings denied, 140 Rust tests, release build and component listing passed.
- Debian 13, Testing and Sid jobs: dry-run upgrade check, package-index availability checks, Neovim headless smoke test, full Rust validation/build and non-root installer/app dry-runs passed.
- Shell job: comment policy, Neovim contract, OpenCode Desktop contract, Lua syntax, ShellCheck, DNS monitor tests, strict DNS egress simulation and TwinDesk Full KVM dry-run passed.

### Remaining acceptance tests before calling the installer hardware-proven

- GitHub CLI was tested through manifest validation, dry-run and the generic version-verification contract; a live package installation was not performed in CI.
- Cloudflare `cf` was tested with a mocked Runner for Node 22 success, Node 20 rejection, user-local installation and version verification; the real npm registry install was not performed in CI.
- OpenCode Desktop `.deb` and the optional app backends were dry-run/contract-tested, not installed on a physical workstation.
- Kiri Lite and TwinDesk Full KVM were not built/installed end-to-end on a Debian host. TwinDesk passed only its dry-run.
- Zram activation across reboot, GRUB BIOS/UEFI boot, greetd/Noctalia Greeter login and reboot, GPU/Hybrid-GPU behavior, and DNS egress behavior on a real VPN/split-DNS network still require hardware or VM acceptance.
- No TUI screenshot was captured from a real interactive console. CI validates the TUI-related Rust logic but does not render the interactive wizard for visual inspection.

The latest green CI is a good gate for a first fresh Debian Sid installation test, not proof that every hardware-specific boot, graphics, VPN or service path has already been accepted on a physical machine.

## Follow-up audit — 2026-12-02

Repository: `riceshower-umamusume/riceshower-debian`, branch `main`.

### Agent application integrations

- **Hermes Agent CLI** and **Hermes Agent Desktop** are separate optional catalog entries. Both use the official NousResearch installer on upstream `main`; Hermes' Bash installer is executed with Bash, not `sh`. Desktop uses `--include-desktop`, verifies the Linux unpacked Electron executable under the Hermes source checkout, and launches through `hermes desktop`. The installer output is not described as an AppImage. Existing `~/.hermes` user data is preserved.
- **Google Research Harness²** is integrated as a CLI, not mislabeled as a GUI. It is built from a pinned upstream source commit and uses uv-managed Python 3.12. Benchmark datasets, Google Cloud credentials, Docker and benchmark-specific setup remain opt-in.
- **Orca Desktop** continues to use the official architecture-aware Linux AppImage updater. Its upstream agent list includes Hermes Agent and Oh My Pi; the catalog documents selecting the installed CLI in Orca's agent picker.
- **DeepSeek Harness Desktop** is pinned to an upstream source commit. The installer checks the upstream Node engine range, installs pinned pnpm 11.28.5 through npm/npx, builds the workspace artifacts and Electron shell, and launches the prepared desktop with `start:desktop`. Upstream does not publish an official Linux release package target, so this is documented as a source-built Linux development desktop rather than a production package.

### Source build and nightly behavior

- Source app checkouts now use shallow partial Git clones. Existing clean checkouts are updated to the pinned commit without deleting untracked dependency/build caches; tracked modifications and unexpected remotes stop the install instead of being overwritten.
- Build recipes are keyed by SHA-256 over the app ID, source URL, commit and ordered build commands. A matching fingerprint skips expensive build steps; install recipes still run to repair launchers/registration. The regression test covers first build, cache hit, and rebuild after a recipe change.
- The interactive Wizard now defaults the Noctalia ecosystem to latest upstream `main` (nightly). The explicit CLI option remains `--latest`; lock-based installs remain available through the non-latest CLI path.

### Test-first and CI evidence

- Agent integration contract tests were added before the manifests/backend changes. CI first failed on the missing `hermes-agent` manifest, then passed after implementation.
- The source-build cache regression test was added before the cache implementation; CI failed because the cache helper did not exist, then passed after implementation.
- GitHub Actions run [#957](https://github.com/riceshower-umamusume/riceshower-debian/actions/runs/46891019321), commit `ed1428dd0434017d55431d2328f3a8fbe78a94ee`, completed successfully:
  - Rust: `cargo fmt`, all-target check, Clippy with warnings denied, all tests, release build.
  - Shell: app integration contracts, ShellCheck, DNS monitor/egress tests, OpenCode Desktop contract, Neovim config checks and TwinDesk dry-run.
  - Debian 13, Testing and Sid: full Rust validation/build and installer/app catalog dry-runs, including Hermes CLI/Desktop, Harness², Orca and DeepSeek Harness Desktop.

### Acceptance limits

CI validates manifest parsing, dry-run plans, backend contracts and the Rust source-cache behavior. It does **not** install or compile the Hermes, Harness², Orca or DeepSeek apps on a physical Debian workstation. Their first real source builds, Electron launches, provider authentication and GUI integration remain to be smoke-tested on the target machine. GPU vendor detection, greetd login/reboot, GRUB BIOS/UEFI, zram after reboot, and strict DNS egress on VPN/split-DNS also remain hardware/VM acceptance items. No interactive TUI screenshot was captured in this run.
