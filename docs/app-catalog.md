# App catalog and installation backends

The `install-app <id>` command reads one TOML file from `apps/`. Supported
`kind` values are `apt`, `source`, `cargo`, `flatpak`, `appimage`,
`appimage_latest`, `upstream_installer`, `desktop_deb`, and `npm_global`.
The installer detects Debian's native architecture with
`dpkg --print-architecture` before selecting architecture-specific packages.

## APT

```toml
id = "example-apt"
name = "Example APT app"
kind = "apt"
repo = "https://packages.example.org/debian"
packages = ["example"]
[packages_by_arch]
amd64 = ["example"]
arm64 = ["example"]
apt_source = "deb [arch=amd64 signed-by=/etc/apt/keyrings/example-apt.gpg] https://packages.example.org/debian stable main"
apt_key_file = "keys/example-apt.gpg"
```

Use `packages_by_arch` when package names differ by architecture; otherwise
`packages` is used. The installer replaces an `arch=amd64` qualifier in
`apt_source` with the detected architecture. Key files must be inside the app
catalog directory and are installed into `/etc/apt/keyrings`. A manifest may
instead provide `apt_key_url` and `apt_key_fingerprint`; the installer accepts
HTTPS only, downloads to a temporary file, checks the full OpenPGP fingerprint
with GnuPG, and only then installs the key. ASCII-armored remote keys are stored
with an `.asc` extension. Do not configure both key mechanisms for one app.

## Git source build

```toml
id = "example-source"
name = "Example source app"
kind = "source"
source_url = "https://github.com/example/project.git"
git_commit = "0123456789abcdef0123456789abcdef01234567"
build_command = ["cd {source} && meson setup build && meson compile -C build"]
install_command = ["cd {source} && meson install -C build --destdir {source}/destdir"]
```

Source apps require a full 40-character commit SHA. The checkout is detached
and verified against that SHA before recipes execute. New checkouts use a shallow
partial clone; clean cached checkouts are fetched and moved to the requested SHA
without deleting untracked build caches such as `node_modules`. Tracked local
changes and unexpected remotes are rejected. Recipe entries are trusted shell
commands maintained by this repository; `{source}` is replaced with the absolute
checkout path. Recipes are not sandboxed. Use explicit, reviewed install commands
and avoid destructive commands. The `{catalog}` token resolves to the app catalog
folder, allowing reviewed helper scripts under the repository `scripts/` folder
to be installed alongside the app.

## Cargo

```toml
id = "example-cargo"
name = "Example Rust app"
kind = "cargo"
source_url = "https://github.com/example/project.git"
git_commit = "0123456789abcdef0123456789abcdef01234567"
cargo_package = "example"
cargo_bin = "example"
```

Cargo apps use `cargo install --git --rev ... --locked` and install into
`~/.local/opt/noctalia-apps/<id>`. Provide a full commit SHA for immutable
reproducibility; a branch name or movable tag is not a reproducible pin.

## Flatpak

```toml
id = "org.example.App"
name = "Example Flatpak"
kind = "flatpak"
flatpak_ref = "org.example.App//stable"
flatpak_remote = "flathub"
```

Flatpaks are installed per-user. The Flathub remote is added if it is missing.

## AppImage

```toml
id = "example-appimage"
name = "Example AppImage"
kind = "appimage"
appimage_url = "https://downloads.example.org/example.AppImage"
appimage_sha256 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
```

AppImages require a SHA-256 digest. Downloads are verified before being made
executable and stored in `~/.local/opt/noctalia-apps/`.

## Latest AppImage

The `appimage_latest` backend is reserved for reviewed upstream projects that
publish stable architecture-specific `latest/download` assets and provide their
own updater. It verifies the downloaded ELF architecture before staging the
AppImage and desktop entry. The Orca manifest uses this backend; it does not
silently accept an arbitrary AppImage URL from the catalog.

## Reviewed upstream installer

The `upstream_installer` backend downloads a reviewed HTTPS installer and passes
its fixed argument list directly, without shell interpolation. The allowlist is
maintained in the Rust backend: Oh My Pi uses its reviewed POSIX-shell installer;
Hermes Agent CLI and Hermes Desktop use the official NousResearch installer under
Bash. Hermes Desktop adds the explicit `--include-desktop` flag to build the
unpacked Electron application. Launch it with `hermes desktop`; the upstream CLI
reuses the prepared build and creates its Linux application-menu entry after the
first successful launch. Arbitrary catalog entries cannot opt into this backend.



## Verified commands

An app can declare a non-shell verification command. The installer runs the
program and arguments directly after installation and fails the app install if
the verification command fails. No shell expansion is performed.

```toml
verify_command = ["gh", "--version"]
```

## GitHub CLI source build

The `gh-cli` catalog entry builds GitHub CLI v2.106.0 from a pinned upstream
Go commit. Debian APT supplies only the Go bootstrap compiler and Make; Go's
`GOTOOLCHAIN=auto` follows the upstream `go.mod` toolchain directive (Go
1.27.4). The installer downloads modules, runs the upstream `go test ./...`
suite, builds the `gh` binary, man pages and Bash/Fish/Zsh completions, then
installs them user-locally under `~/.local`. It does not add the GitHub CLI
third-party APT repository or authenticate automatically. Refreshes reuse the
Go module and build caches when the pinned source and build fingerprint match.


## npm global

The Cloudflare `cf` CLI is installed from the official npm package:

```toml
id = "cloudflare-cli"
name = "Cloudflare cf CLI"
kind = "npm_global"
npm_package = "cf"
min_node_major = 22
verify_command = ["cf", "--version"]
```

The installer requires Node.js 22 or newer, verifies both `node` and `npm`,
installs into the current user's `~/.local` prefix (not system-wide), then runs
the installed `~/.local/bin/cf --version` executable. The installer does not
run `cf login`, write API tokens, or install Wrangler / cloudflared. If the
installed Node.js is older than 22, the app install stops with an actionable
error; it does not silently add a third-party Node.js repository.

Noctalia's GUI management actions use the session Polkit agent through `pkexec`. The runtime package is declared explicitly for Debian stable, Testing and Sid; the Polkit development packages alone do not provide the `pkexec` executable. Debian's `pkexec` package also installs its required `polkitd` service dependencies.

## Fcitx5 Lotus source build

The `fcitx5-lotus` app checks out a pinned upstream revision and builds its
Fcitx addon, Vietnamese dictionary, Qt6 settings GUI, uinput server and upstream
headless test suite. Debian APT supplies the compiler and native development /
runtime dependencies only; the Lotus application itself is not installed from
the third-party APT repository.

The source-build smoke test applies a narrowly scoped patch to the upstream
`runtime_safety` test only: descriptor growth still fails, while a one-off
reduction in `/proc/self/fd` counts does not fail the leak check. This avoids a
false failure when the process closes an unrelated transient descriptor. The
patch does not modify the Lotus production source or disable the test.

CMake is configured with `CMAKE_INSTALL_PREFIX=/usr/local` and
`FCITX_INSTALL_USE_FCITX_SYS_PATHS=OFF`. This is important: Fcitx's CMake
package otherwise adopts its system `/usr` paths when installed alongside the
distribution's Fcitx. The app therefore installs its addon, metadata,
dictionary, binaries, systemd unit, udev rule, sysusers file and module-load
configuration under `/usr/local`, outside APT's package-owned files. It then
creates the Lotus uinput proxy account, reloads udev/systemd, enables the
`fcitx5-lotus-server@<user>.service` instance and adds
`/usr/local/lib/fcitx5` to the user's Fcitx addon search path. Log out and
back in and restart Fcitx5 to load the newly installed addon.

## OpenCode Desktop source build

The `opencode-desktop` catalog entry checks out a pinned OpenCode commit and
uses Bun 1.4.4 with the upstream lockfile. It builds the matching CLI executable
from the same checkout, runs the desktop package typecheck and tests, builds the
Electron desktop shell, then asks electron-builder for only the Debian package
for the detected architecture. Before APT installs that locally generated
package, the installer checks its package name and Debian architecture with
`dpkg-deb`. The app can be installed or refreshed through
`./install.sh install-app opencode-desktop`.

This is a source build of the OpenCode application and its CLI. Electron and its
Chromium runtime remain the upstream prebuilt binaries pinned by the lockfile;
RiceShower does not rebuild Chromium. The desktop package uses the production
channel and the upstream app's own update mechanism.

## Dry-run and installed app state

`./install.sh install-app <id> --dry-run` prints the selected backend plan and
does not install or write state. Successful installs are recorded in
`~/.local/state/noctalia-setup/apps.toml`, including backend, reference/version,
detected architecture, and install timestamp. This state is separate from the
system component state.

The app catalog contains Brave Origin Nightly, official Mozilla Firefox Nightly,
and Fcitx5 Lotus (built from source), the optional GitHub CLI and Cloudflare `cf` CLI, and OpenCode Desktop. Additional
backend-specific apps are added by committing reviewed TOML manifests. The
installer does not infer arbitrary build commands or download unverified
AppImages.


## Agent CLIs and desktop applications

The optional agent catalog keeps command-line agents separate from desktop shells.
Selecting one app does not silently select another.

| App ID | Upstream | Install behavior |
| --- | --- | --- |
| `hermes-agent` | `NousResearch/hermes-agent` | Official source installer, upstream `main`, CLI only |
| `hermes-desktop` | `NousResearch/hermes-agent` | Official source installer with `--include-desktop`; builds an unpacked Electron app locally |
| `harness2` | `google-research/harness2` | Pinned source checkout, uv-managed Python 3.12, Harness² CLI |
| `orca` | `stablyai/orca` | Official Linux AppImage, self-updating |
| `deepseek-harness-desktop` | `deepseek-ai/deepseek-harness` | Pinned source checkout and user-local Electron launcher |
| `firefox-nightly` | Mozilla Firefox Nightly | Official Mozilla APT repository, fingerprint-verified signing key, auto-updates via APT |

Example:

```bash
./install.sh list-apps
./install.sh install-app hermes-agent --dry-run
./install.sh install-app hermes-desktop --dry-run
./install.sh install-app harness2 --dry-run
./install.sh install-app orca --dry-run
./install.sh install-app deepseek-harness-desktop --dry-run
```

Hermes CLI and Desktop are separate catalog entries. Both use the official installer and preserve the user's `~/.hermes` data. On Linux, `--include-desktop` prepares an unpacked Electron app inside the Hermes source checkout; it does not produce an AppImage or a signed stable bundle. Run `hermes desktop` to launch the prepared app. The upstream CLI builds or reuses the unpacked artifact and registers the Linux application-menu entry after the first successful launch.

Harness² is a research/benchmark CLI, not a desktop GUI. Its core Python package targets Python 3.12 or 3.13. Benchmark data, Google Cloud authentication, Docker, and benchmark-specific setup are deliberately not run during base installation. After installing the CLI, run `harness2-setup <bench>` only for the benchmark you intend to use.

Orca uses the official Linux AppImage release and does not build Electron from source. Its self-updater owns application updates. The official agent list includes both Hermes Agent and Oh My Pi; install the corresponding CLI catalog entry and select it from Orca's agent picker.

DeepSeek Harness Desktop is in developer preview. The upstream Electron package target currently lists macOS and Windows, not Linux. RiceShower therefore checks out a pinned upstream revision, installs its workspace dependencies, builds the upstream artifacts and Electron shell, then adds a user-local launcher that runs `start:desktop` against those prepared artifacts. Launching the app does not rebuild the source each time. This is a source-run development desktop, not an official Linux release package. The current upstream requires Node.js ^24.22.3 or >=26.13.1; the launcher obtains pinned pnpm 11.28.5 through npm/npx. Re-check upstream compatibility before updating the pin.

Source-backed applications use `~/.cache/noctalia-setup/apps/<id>`. Existing clean checkouts are fetched and reset to the requested immutable commit without deleting untracked build caches such as `node_modules`; tracked local edits or an unexpected origin cause the installer to stop rather than overwrite the checkout. `prepare_command` reconciles host packages and runtime services on every install, even when the source build is cached. Build recipes are keyed by a SHA-256 fingerprint of source URL, commit, preparation commands and ordered build commands. A matching marker at `~/.cache/noctalia-setup/apps/<id>.build-fingerprint` skips expensive build recipes, while preparation and install recipes still run so dependencies, services, launchers and registrations can be repaired. Remove that marker to force a rebuild. uv and pnpm keep their own dependency caches. The interactive Wizard defaults the Noctalia ecosystem to the latest upstream `main` branch (nightly); non-interactive users can select the same behavior with `./install.sh install --latest`.

## NeoHtop Desktop

The `neohtop` app is built from the pinned upstream Rust/Tauri 2 and Svelte
source revision. The build uses Debian APT for Tauri/WebKitGTK native
prerequisites, npm's lockfile-driven `npm ci`, the upstream Svelte type check
and metrics test, and a Rust stable toolchain. It installs a user-local
executable at `~/.local/bin/neohtop` plus a desktop entry; it does not download
the upstream prebuilt .deb or AppImage. Build recipes are fingerprinted, so
unchanged source and build instructions reuse the existing build cache.

NeoHtop is a desktop system monitor, not a replacement for the terminal tools
already in RiceShower. Its GPU telemetry depends on what the Linux driver
exposes: AMD amdgpu sysfs and NVIDIA NVML provide richer counters, while other
adapters may be limited to DRM inventory. Do not run it as root to obtain
additional process visibility.

## Translation applications

Crow Translate is installed from Debian's own `crow-translate` package. Debian
13 currently ships the older 2.11 series; Testing and Sid provide the current
4.x series. It is a lightweight Qt desktop translator with OCR and selection
translation support. Run it with `crow` or launch it from the application menu.

Luna Translator is deployed as a self-hosted Web workspace from a pinned
upstream source commit. RiceShower installs Debian's Docker Engine and Compose,
enables the Docker service, builds the upstream backend and web containers, and
binds the web UI to localhost port 8088. It starts in simulation mode and does
not require or generate API credentials. Configure provider keys only in
`~/.local/share/luna-translator/.env`. Use `luna-translator start|stop|restart|update|status|logs|open|password`
to manage the deployment. Stopping it preserves the named data volume.

## llama.cpp CLI runtime

The `llama-cpp` app builds the upstream llama.cpp source for the local CPU and
installs `llama-cli` and `llama-server` wrappers under `~/.local/bin`.
The build enables the native CPU backend and vendor-neutral Vulkan backend
using Debian's Vulkan loader headers, SPIR-V headers (`spirv-headers`), shader
compiler (`glslc`), and Mesa runtime. Unrelated examples and tool installs are
disabled; RiceShower stages only the `llama-cli` and `llama-server` binaries
plus the shared runtime libraries they need. This supports Vulkan-capable AMD,
Intel, and NVIDIA drivers without assuming one GPU vendor; CPU inference remains
available as a fallback. CUDA is deliberately left disabled because its toolkit
is a large vendor-specific build dependency. The model directory is created at
`~/.local/share/llama.cpp/models`, but no model is downloaded and no server
is started. Place your GGUF model there and invoke, for example,
`llama-cli -m "$LLAMA_CPP_MODELS/model.gguf"`. Use
`llama-server -m "$LLAMA_CPP_MODELS/model.gguf" --host 127.0.0.1` when you
explicitly want the local OpenAI-compatible server. Add `-ngl 99` to request GPU layer offload when the active Vulkan driver supports it. Source
`~/.local/bin/llama-env.sh` to export `LLAMA_CPP_HOME` and
`LLAMA_CPP_MODELS` into the current shell.


## Desktop applications

The optional desktop catalog includes the following applications:

| App ID | Distribution | Notes |
| --- | --- | --- |
| `localsend` | Official LocalSend Flathub app | Local-network file transfer |
| `spotify` | Spotify's signed Debian APT repository | Official amd64 Linux client; key fingerprint is checked before enabling the repository |
| `obs-studio` | Debian APT (`obs-studio`, `obs-plugins`) | Recording and streaming; hardware encoders depend on GPU drivers |
| `telegram` | Telegram Desktop Flathub app | Published by Telegram FZ-LLC |
| `keepass` | Official KeePass 2.62 portable ZIP, SHA-256 pinned; Debian Mono runtime | Original KeePass by Dominik Reichl; deliberately not KeePassXC and avoids Debian Sid's currently uninstallable `keepass2` package |
| `retroarch` | Debian APT | A post-install hook enables Online Updater/Core Downloader and creates writable per-user core and info directories |
| `vscode` | Microsoft's signed Debian APT repository | Microsoft Visual Studio Code, not VSCodium |

RetroArch's Debian package normally hides the Core Downloader and points at a
system-owned core directory. RiceShower runs
`scripts/enable-retroarch-core-downloads.py` after installation to set
`menu_show_online_updater` and `menu_show_core_updater` to true and move
`libretro_directory` and `libretro_info_path` under the user's RetroArch
configuration directory. The helper preserves unrelated settings, replaces
stale values, removes duplicate copies of the four managed keys, and is safe
to run repeatedly. It does not download cores, BIOS files, games, or copyrighted
content. Use RetroArch's Online Updater → Core Downloader to select cores
yourself.

Install any of these optional applications from the CLI with
`./install.sh install-app <app-id>`; list them with
`./install.sh list-apps`. The TUI and GUI app managers use the same catalog.
Use `--dry-run` to inspect the install plan before making changes.
