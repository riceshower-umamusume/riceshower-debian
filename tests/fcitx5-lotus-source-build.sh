#!/bin/sh
set -eu
repository="https://github.com/LotusInputMethod/fcitx5-lotus.git"
commit="e87b261c66b66d8241d26fe310a3708db1c68605"
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
case "${1:-}" in
  --install-deps)
    if [ "$(id -u)" -ne 0 ]; then
      printf '%s\n' "Run --install-deps as root" >&2
      exit 1
    fi
    apt-get update
    apt-get install -y --no-install-recommends \
      acl build-essential cmake dbus-daemon extra-cmake-modules fcitx5 \
      fcitx5-modules-dev gettext hicolor-icon-theme libdbus-1-dev \
      libevdev-dev libfcitx5config-dev libfcitx5core-dev libfcitx5utils-dev \
      libgl-dev libinput-dev libnotify-dev libqt6opengl6-dev libudev-dev \
      libwayland-bin libwayland-dev libxcb-xtest0-dev libxcb1-dev ninja-build \
      pkg-config qt6-base-dev qt6-declarative-dev qml6-module-qtquick \
      qml6-module-qtquick-controls qml6-module-qtquick-dialogs \
      qml6-module-qtquick-layouts qml6-module-qtquick-templates \
      qml6-module-qtquick-window qml6-module-qtqml qml6-module-qtqml-models \
      qml6-module-qtqml-workerscript libqt6svg6 xauth xvfb
    exit 0
    ;;
  --help|-h)
    printf '%s\n' "Usage: $0 [--install-deps]" "Without arguments, build and test the pinned source, then verify the staged /usr/local installation layout."
    exit 0
    ;;
  "")
    ;;
  *)
    printf 'Unknown option: %s\n' "$1" >&2
    exit 2
    ;;
esac
for command in cmake ninja git xvfb-run dbus-run-session wayland-scanner setfacl fcitx5; do
  command -v "$command" >/dev/null 2>&1 || {
    printf 'Missing build dependency: %s\n' "$command" >&2
    exit 1
  }
done
build_tmp="$HOME/.cache/noctalia-setup/tmp/fcitx5-lotus-test"
mkdir -p "$build_tmp"
available_kib="$(df -Pk "$build_tmp" | awk 'END {print $4}')"
available_inodes="$(df -Pi "$build_tmp" | awk 'END {print $4}')"
case "$available_kib" in ''|*[!0-9]*) printf '%s\n' "Cannot determine Fcitx5 Lotus free disk space" >&2; exit 1 ;; esac
[ "$available_kib" -ge 4194304 ] || { printf '%s\n' "Fcitx5 Lotus build requires at least 4 GiB free in $build_tmp" >&2; exit 1; }
case "$available_inodes" in
  -) ;;
  ''|*[!0-9]*) printf '%s\n' "Cannot determine Fcitx5 Lotus free inode count" >&2; exit 1 ;;
  *) [ "$available_inodes" -ge 10000 ] || { printf '%s\n' "Fcitx5 Lotus build requires at least 10000 free inodes in $build_tmp" >&2; exit 1; } ;;
esac
export TMPDIR="$build_tmp" TMP="$build_tmp" TEMP="$build_tmp"
export CMAKE_BUILD_PARALLEL_LEVEL=8 MAKEFLAGS=-j8
build_root=$(mktemp -d "$build_tmp/riceshower-lotus.XXXXXX")
trap 'rm -rf "$build_root"' EXIT HUP INT TERM
source_dir="$build_root/source"
stage="$build_root/stage"
mkdir -p "$source_dir" "$stage"
git -C "$source_dir" init -q
git -C "$source_dir" remote add origin "$repository"
git -C "$source_dir" fetch --depth=1 origin "$commit"
git -C "$source_dir" checkout --detach FETCH_HEAD
git -C "$source_dir" apply "$root/tests/patches/fcitx5-lotus-runtime-safety.patch"
cmake -S "$source_dir" -B "$source_dir/build" -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=/usr/local -DCMAKE_INSTALL_LIBDIR=lib -DFCITX_INSTALL_USE_FCITX_SYS_PATHS=OFF -DBUILD_TESTING=ON -DBUILD_UINPUT=ON -DBUILD_QML_SETTING=ON -DLOTUS_FCITX5_EXECUTABLE=/usr/bin/fcitx5 -DLOTUS_SERVER_EXECUTABLE=/usr/local/bin/fcitx5-lotus-server -DLOTUS_SETFACL_EXECUTABLE=/usr/bin/setfacl
cmake --build "$source_dir/build" --parallel 2
runtime_dir="$build_root/runtime"
mkdir -m 700 "$runtime_dir"
chmod 700 "$runtime_dir"
export XDG_RUNTIME_DIR="$runtime_dir"
xvfb-run -a dbus-run-session -- ctest --test-dir "$source_dir/build" --output-on-failure
DESTDIR="$stage" cmake --install "$source_dir/build"
test -s "$stage/usr/local/lib/fcitx5/liblotus.so"
test -s "$stage/usr/local/share/fcitx5/addon/lotus.conf"
test -s "$stage/usr/local/share/fcitx5/inputmethod/lotus.conf"
test -s "$stage/usr/local/share/fcitx5/lotus/vietnamese.cm.dict"
test -x "$stage/usr/local/bin/fcitx5-lotus-server"
test -x "$stage/usr/local/bin/fcitx5-lotus-settings"
test -s "$stage/usr/local/lib/systemd/system/fcitx5-lotus-server@.service"
test -s "$stage/usr/local/lib/udev/rules.d/99-lotus.rules"
test -s "$stage/usr/local/lib/sysusers.d/lotus.conf"
test -s "$stage/usr/local/lib/modules-load.d/fcitx5-lotus.conf"
printf '%s\n' "Fcitx5 Lotus source build, tests, and /usr/local staging passed"
