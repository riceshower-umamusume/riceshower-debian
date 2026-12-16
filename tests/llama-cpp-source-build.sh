#!/bin/sh
set -eu
repository="https://github.com/ggml-org/llama.cpp.git"
commit="a274a3948fa5c917d54a3f28fe8af74bca513688"
case "${1:-}" in
  --install-deps)
    if [ "$(id -u)" -ne 0 ]; then
      printf '%s\n' "Run --install-deps as root" >&2
      exit 1
    fi
    apt-get update
    apt-get install -y --no-install-recommends build-essential cmake git ccache libcurl4-openssl-dev libvulkan-dev spirv-headers glslc mesa-vulkan-drivers
    exit 0
    ;;
  --help|-h)
    printf '%s\n' "Usage: $0 [--install-deps]" "Without arguments, build the pinned CPU + Vulkan llama.cpp CLI and server, then stage and smoke-test both binaries."
    exit 0
    ;;
  "")
    ;;
  *)
    printf 'Unknown option: %s\n' "$1" >&2
    exit 2
    ;;
esac
for required_file in /usr/include/spirv/unified1/spirv.hpp /usr/share/cmake/SPIRV-Headers/SPIRV-HeadersConfig.cmake; do
  if [ ! -f "$required_file" ]; then
    printf '%s\n' "Missing Vulkan build dependency file: $required_file (install spirv-headers)" >&2
    exit 1
  fi
done
for command in git cmake ccache glslc; do
  command -v "$command" >/dev/null 2>&1 || {
    printf 'Missing build dependency: %s\n' "$command" >&2
    exit 1
  }
done
build_tmp="$HOME/.cache/noctalia-setup/tmp/llama-cpp-test"
mkdir -p "$build_tmp"
available_kib="$(df -Pk "$build_tmp" | awk 'END {print $4}')"
available_inodes="$(df -Pi "$build_tmp" | awk 'END {print $4}')"
case "$available_kib" in ''|*[!0-9]*) printf '%s\n' "Cannot determine llama.cpp free disk space" >&2; exit 1 ;; esac
[ "$available_kib" -ge 8388608 ] || { printf '%s\n' "llama.cpp build requires at least 8 GiB free in $build_tmp" >&2; exit 1; }
case "$available_inodes" in
  -) ;;
  ''|*[!0-9]*) printf '%s\n' "Cannot determine llama.cpp free inode count" >&2; exit 1 ;;
  *) [ "$available_inodes" -ge 10000 ] || { printf '%s\n' "llama.cpp build requires at least 10000 free inodes in $build_tmp" >&2; exit 1; } ;;
esac
export TMPDIR="$build_tmp" TMP="$build_tmp" TEMP="$build_tmp"
export CMAKE_BUILD_PARALLEL_LEVEL=8 MAKEFLAGS=-j8
build_root=$(mktemp -d "$build_tmp/riceshower-llama.XXXXXX")
trap 'rm -rf "$build_root"' EXIT HUP INT TERM
source_dir="$build_root/source"
stage="$build_root/stage"
git clone --filter=blob:none --depth=1 --no-checkout "$repository" "$source_dir"
git -C "$source_dir" checkout --detach "$commit"
test "$(git -C "$source_dir" rev-parse HEAD)" = "$commit"
cmake -S "$source_dir" -B "$source_dir/build" -DCMAKE_BUILD_TYPE=Release -DGGML_NATIVE=ON -DGGML_CUDA=OFF -DGGML_VULKAN=ON -DLLAMA_BUILD_SERVER=ON -DLLAMA_BUILD_TESTS=OFF -DLLAMA_BUILD_EXAMPLES=OFF -DLLAMA_TOOLS_INSTALL=OFF
cmake --build "$source_dir/build" --config Release --parallel 2 --target llama-cli llama-server
cmake --install "$source_dir/build" --prefix "$stage/usr/local"
install -d "$stage/usr/local/bin" "$stage/usr/local/lib"
for name in llama-cli llama-server; do
  install -m 0755 "$source_dir/build/bin/$name" "$stage/usr/local/bin/$name"
done
for library in "$source_dir/build/bin/"*.so*; do
  [ -f "$library" ] || continue
  install -m 0644 "$library" "$stage/usr/local/lib/$(basename "$library")"
done
test -x "$stage/usr/local/bin/llama-cli"
test -x "$stage/usr/local/bin/llama-server"
LD_LIBRARY_PATH="$stage/usr/local/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" "$stage/usr/local/bin/llama-cli" --version
LD_LIBRARY_PATH="$stage/usr/local/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" "$stage/usr/local/bin/llama-server" --version
printf '%s\n' "llama.cpp CPU + Vulkan source build, install staging, and CLI/server smoke tests passed"
