#!/usr/bin/env bash
set -Eeuo pipefail

GUI_BUILD_MODULES=(wayland-client xkbcommon xkbcommon-x11 egl)
REQUIRED_PACKAGES=(
  build-essential
  binutils
  ca-certificates
  curl
  pkg-config
  libwayland-dev
  libxkbcommon-dev
  libxkbcommon-x11-dev
  libx11-dev
  libxcb1-dev
  libxrandr-dev
  libxi-dev
  libxcursor-dev
  libxinerama-dev
  libxfixes-dev
  libxext-dev
  libegl1-mesa-dev
  libudev-dev
)

toolchain_ready() {
  command -v cc >/dev/null 2>&1 &&
    command -v ld >/dev/null 2>&1 &&
    command -v pkg-config >/dev/null 2>&1 &&
    pkg-config --exists "${GUI_BUILD_MODULES[@]}"
}

if toolchain_ready; then
  printf 'Native compiler, linker, and GUI build dependencies are already available.\n'
  exit 0
fi

if ! command -v sudo >/dev/null 2>&1; then
  printf 'Missing native build dependencies; install sudo or run the package bootstrap as an administrator.\n' >&2
  exit 1
fi

printf 'Installing the native compiler, linker, and Noctalia GUI build dependencies...\n'
sudo apt-get update
sudo apt-get install -y --no-install-recommends "${REQUIRED_PACKAGES[@]}"

if ! toolchain_ready; then
  printf 'Native build dependencies were installed, but cc, ld, or required GUI pkg-config modules are still unavailable.\n' >&2
  exit 1
fi

printf 'Native compiler, linker, and GUI build dependencies are ready.\n'
