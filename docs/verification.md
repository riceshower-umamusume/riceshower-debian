# Verification log

Date: 2026-11-28. This file records live commands and outputs, not design
intent. The VM is disposable; the host commands are read-only.

## Host GPU and display (real hardware)

```
$ lspci -nn | grep VGA
03:00.0 VGA compatible controller [0300]: Advanced Micro Devices, Inc. [AMD/ATI]
Polaris 20 XL/XTR [Radeon RX 580 2048SP / RX 590 GME] [1002:6fdf] (rev ef)

$ ./target/release/noctalia-setup hardware
gpu: amd
recommended packages: firmware-amd-graphics, mesa-vulkan-drivers, vulkan-tools
  DP-1: 1920x1080@144
suggested display config:
[output.DP-1]
mode = "1920x1080@144"
position = [0, 0]
scale = 1.0
```

Vulkan was checked without installing anything on the host: `vulkan-tools` and
`libvulkan1` debs were downloaded to the session scratchpad, extracted, and run
with `LD_LIBRARY_PATH`:

```
GPU0:
  apiVersion    = 1.4.354
  driverVersion = 26.2.7
  deviceType    = PHYSICAL_DEVICE_TYPE_DISCRETE_GPU
  deviceName    = AMD Radeon RX 580 2048SP (RADV POLARIS10)
  driverName    = radv
  driverInfo    = Mesa 26.2.7-1
GPU1:
  deviceType    = PHYSICAL_DEVICE_TYPE_CPU
  deviceName    = llvmpipe (LLVM 22.1.8, 256 bits)
```

So `gpu=unknown` earlier was the GPU-less QEMU VM, not the detector. The host
detects AMD, picks the AMD firmware/Mesa/Vulkan packages and the 144Hz mode.

## Debian sid VM: full profile install

Clean Debian sid QEMU VM, 8 vCPU/12 GB, no GPU:

```
./install.sh install --yes
profiles: Debian base, Full workstation, Steam and gaming, Zsh + Starship terminal
profile packages (41): ... steam-installer steam-devices mangohud gamemode gamescope ...
source tools: starship
system: enabled apt components contrib, non-free, non-free-firmware
system: added architecture i386
install complete
```

Verified afterward:

```
/usr/local/bin/starship            -> starship 1.22.1 (source build)
/usr/local/bin/noctalia            -> noctalia v5.6.0 (2dfc0b5b6343)
/usr/local/bin/umbriel             -> umbriel 0.1.0 (a909081a934a)
/usr/local/bin/luciole             -> luciole 0.1.0 (ea29c1c65eeb)
steam-installer 1:1.0.0.87~ds-3    steampath /usr/games/steam
mangohud 0.8.4+dfsg-1+b2           gamemode 1.8.2-2+b2
gamescope 3.16.24+ds-2             vulkan-tools installed
libgl1-mesa-dri:i386 / libglx-mesa0:i386 / libvulkan1:i386 installed
~/.config/starship.toml, ~/.zshrc, ~/.config/environment.d/90-gaming.conf applied
```

A preconfigured VM dry-run printed `blocking: no`. On a fresh image,
`blocking: yes` can be shown for build tools that are not installed yet but
are included in the planned APT package set. A real install installs those
packages and reruns preflight before building or deploying.

## Automated CI refresh (2026-11-29)

[CI run 167](https://github.com/riceshower-umamusume/riceshower-debian/actions/runs/46229010385)
completed successfully. It passed Rust formatting, Clippy with warnings
denied, all 86 unit tests, release build, and `install.sh list-components`.
ShellCheck passed for both installer shell scripts. Debian 13, Testing and Sid
containers all passed the Rust checks and ran
`install.sh install --dry-run --greeter --latest` as an unprivileged user.
The matrix also asserts that `upgrade-to-sid.sh --dry-run` refuses to run
`full-upgrade` on Sid while still showing a conversion plan on Stable/Testing.

## Source builds for gaming tools

Pinned recipes (in `manifest/tools/`):

| Tool | Version | Commit | Build/tests in sid VM |
| --- | --- | --- | --- |
| Gamescope | 3.17.0 | `e6674a98118ca7b098b98a3874b8f195ae1bf750` | 75 tests pass, install to staging OK |
| MangoHud | v0.8.4 | `992103e4fb744897826de04ea00a2f71e7018214` | 1 test pass, install to staging OK |
| GameMode | 1.8.2 | `c54d6d4243b0dd0afcb49f2c9836d432da171a2b` | 1 test pass, install to staging OK |

Gamescope needs submodules (`wlroots`, `libliftoff`, `vkroots`,
`libdisplay-info`, `openvr`, `reshade`, `SPIRV-Headers`). The source cache only
allows them when the tool manifest sets `allow_submodules = true`; otherwise the
existing submodule policy still fails the fetch.

The engine path was verified too: `install --profile gaming` built and deployed
GameMode and Gamescope to `/usr/local` (source cache now ignores generated
untracked files such as Meson `.wraplock`/wrapped subprojects while still
rejecting tracked modifications). MangoHud was built and deployed with
`build --tool mangohud --deploy`. Live paths/versions:

```
/usr/local/bin/gamemoded   gamemode version v1.8.2
/usr/local/bin/gamescope   gamescope version e6674a9
/usr/local/bin/mangohud    v0.8.4
```

A real Vulkan frame was also submitted on the host GPU with the extracted
`vkcube` binary (no host install):

```
Selected WSI platform: wayland
Selected GPU 0: AMD Radeon RX 580 2048SP (RADV POLARIS10), type: DiscreteGpu
```

## Terminal

```
$ zsh -ic 'print -r -- $PROMPT; alias ls'
... starship prompt command ...
ls='eza --icons --group-directories-first'
```

The `zle` warning in a non-TTY `zsh -ic` is expected; interactive zsh loads
zsh-autosuggestions and zsh-syntax-highlighting normally. After
`config`, the VM reported `SHELL=/usr/bin/zsh`; `bindkey` showed:

```
"^R" fzf-history-widget
"^T" fzf-file-widget
"^[c" fzf-cd-widget
```

## Automated checks

```
cargo fmt --all --check                  OK
cargo clippy --all-targets -- -D warnings OK
cargo test --all                         86 passed
```


## GPU detection: PCI fallback

GPU discovery reads display-class devices from `/sys/bus/pci/devices` first, so
a GPU remains visible even when firmware failure prevents the kernel from creating
a DRM card. DRM card symlinks enrich the result with DRM availability, and the
PCI driver's symlink reports the bound kernel driver independently. The detector
does not install firmware or change kernel/driver configuration.
