#!/usr/bin/env bash
set -Eeuo pipefail

MIN_RUST_MAJOR=1
MIN_RUST_MINOR=88
CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export CARGO_HOME RUSTUP_HOME
export PATH="$CARGO_HOME/bin:$PATH"

PROJECT_ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
REQUESTED_CARGO="${1:-}"

version_is_supported() {
    local executable="$1"
    local output major minor
    [ -x "$executable" ] || return 1
    output=$("$executable" --version 2>/dev/null) || return 1
    if [[ ! $output =~ ([0-9]+)\.([0-9]+)\.([0-9]+) ]]; then
        return 1
    fi
    major="${BASH_REMATCH[1]}"
    minor="${BASH_REMATCH[2]}"
    (( major > MIN_RUST_MAJOR || (major == MIN_RUST_MAJOR && minor >= MIN_RUST_MINOR) ))
}

candidate_cargo="$REQUESTED_CARGO"
if [[ -z $candidate_cargo ]]; then
    candidate_cargo=$(command -v cargo 2>/dev/null || true)
fi
if [[ -z $candidate_cargo && -x "$CARGO_HOME/bin/cargo" ]]; then
    candidate_cargo="$CARGO_HOME/bin/cargo"
fi

if [[ -n $candidate_cargo && -x $candidate_cargo ]]; then
    candidate_dir=$(dirname -- "$candidate_cargo")
    candidate_rustc="$candidate_dir/rustc"
    if [[ ! -x $candidate_rustc ]]; then
        candidate_rustc=$(command -v rustc 2>/dev/null || true)
    fi
    if [[ -n $candidate_rustc ]] && version_is_supported "$candidate_cargo" && version_is_supported "$candidate_rustc"; then
        printf '%s\n' "$candidate_cargo"
        exit 0
    fi
fi

if ! command -v curl >/dev/null 2>&1; then
    if ! command -v apt-get >/dev/null 2>&1 || ! command -v sudo >/dev/null 2>&1; then
        printf 'Rust 1.88 or newer is required; install curl and ca-certificates, then rerun this installer.\n' >&2
        exit 1
    fi
    printf 'Installing curl and CA certificates for the official Rust toolchain bootstrap...\n' >&2
    sudo apt-get update
    sudo apt-get install -y curl ca-certificates
fi

if ! command -v curl >/dev/null 2>&1; then
    printf 'curl is still unavailable after installing its Debian packages.\n' >&2
    exit 1
fi

temporary_directory=$(mktemp -d "${TMPDIR:-/tmp}/riceshower-rustup.XXXXXX")
cleanup() {
    rm -rf -- "$temporary_directory"
}
trap cleanup EXIT HUP INT TERM

printf 'Bootstrapping the official stable Rust toolchain (minimum 1.88)...\n' >&2
curl --fail --location --silent --show-error --proto '=https' --tlsv1.2 \
    --output "$temporary_directory/rustup-init.sh" https://sh.rustup.rs
sh "$temporary_directory/rustup-init.sh" -y --profile minimal --default-toolchain stable >&2

candidate_cargo="$CARGO_HOME/bin/cargo"
candidate_rustc="$CARGO_HOME/bin/rustc"
if ! version_is_supported "$candidate_cargo" || ! version_is_supported "$candidate_rustc"; then
    printf 'Rustup completed, but Cargo and rustc 1.88 or newer could not be verified.\n' >&2
    exit 1
fi

cd "$PROJECT_ROOT"
printf '%s\n' "$candidate_cargo"
