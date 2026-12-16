#!/bin/sh
set -eu
repository="https://github.com/cli/cli.git"
commit="529111a21612ff1e29dc45e567a157df24e0e243"
case "${1:-}" in
  --install-deps)
    if [ "$(id -u)" -ne 0 ]; then
      printf '%s\n' "Run --install-deps as root" >&2
      exit 1
    fi
    apt-get update
    apt-get install -y --no-install-recommends build-essential ca-certificates git golang-go make
    exit 0
    ;;
  --help|-h)
    printf '%s\n' "Usage: $0 [--install-deps]" "Without arguments, build/test the pinned GitHub CLI source and verify its staged user-install layout."
    exit 0
    ;;
  "")
    ;;
  *)
    printf 'Unknown option: %s\n' "$1" >&2
    exit 2
    ;;
esac
for command in git go make; do
  command -v "$command" >/dev/null 2>&1 || {
    printf 'Missing build dependency: %s\n' "$command" >&2
    exit 1
  }
done
build_tmp="$HOME/.cache/noctalia-setup/tmp/gh-cli-test"
mkdir -p "$build_tmp"
available_kib=$(df -Pk "$build_tmp" | awk 'END {print $4}')
[ "$available_kib" -ge 6291456 ] || {
  printf 'GitHub CLI test build requires at least 6 GiB free at %s; found %s KiB\\n' "$build_tmp" "$available_kib" >&2
  exit 1
}
build_root=$(mktemp -d "$build_tmp/riceshower-gh.XXXXXX")
trap 'rm -rf "$build_root"' EXIT HUP INT TERM
source_dir="$build_root/source"
stage="$build_root/stage"
mkdir -p "$source_dir" "$stage"
git -C "$source_dir" init -q
git -C "$source_dir" remote add origin "$repository"
git -C "$source_dir" fetch --depth=1 origin "$commit"
git -C "$source_dir" checkout --detach FETCH_HEAD
cd "$source_dir"
export TMPDIR="$build_tmp"
export GOCACHE="$HOME/.cache/noctalia-setup/go-build/gh-cli-test"
export GOMODCACHE="$HOME/.cache/noctalia-setup/go-mod/gh-cli-test"
export GOMAXPROCS=8
export GOFLAGS=-p=8
mkdir -p "$GOCACHE" "$GOMODCACHE"
GOTOOLCHAIN=auto go mod download
GOTOOLCHAIN=auto go test -p 8 ./...
GOTOOLCHAIN=auto GH_VERSION=2.106.0 make bin/gh manpages completions
GOTOOLCHAIN=auto GH_VERSION=2.106.0 make install prefix="$stage/usr/local"
test -x "$stage/usr/local/bin/gh"
version_output=$("$stage/usr/local/bin/gh" --version)
printf '%s\n' "$version_output"
printf '%s\n' "$version_output" | grep -F "gh version 2.106.0"
test -s "$stage/usr/local/share/man/man1/gh.1"
test -s "$stage/usr/local/share/bash-completion/completions/gh"
test -s "$stage/usr/local/share/fish/vendor_completions.d/gh.fish"
test -s "$stage/usr/local/share/zsh/site-functions/_gh"
printf '%s\n' "GitHub CLI source build, Go tests, and staged install passed"
