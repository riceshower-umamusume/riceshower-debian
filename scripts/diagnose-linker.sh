#!/usr/bin/env bash
set -Eeuo pipefail

section() { printf '\n===== %s =====\n' "$1"; }
command_info() {
    local name="$1"
    printf '%-20s' "$name"
    if command -v "$name" >/dev/null 2>&1; then
        command -v "$name"
    else
        printf 'NOT FOUND\n'
    fi
}

section "RiceShower linker diagnostic"
printf 'Date: '; date -Is 2>/dev/null || date
printf 'User: %s\n' "${USER:-unknown}"
printf 'Working directory: %s\n' "$PWD"
printf 'Kernel: '; uname -a
printf 'Distro: '; ( . /etc/os-release 2>/dev/null && printf '%s %s (%s)\n' "${PRETTY_NAME:-unknown}" "${VERSION_ID:-}" "${VERSION_CODENAME:-}" ) || true

section "Executable resolution"
for tool in gcc g++ cc c++ ld collect2 rustc cargo clang clang++ pkg-config; do command_info "$tool"; done
printf '\nPATH=%s\n' "${PATH:-<unset>}"
printf 'GCC_EXEC_PREFIX=%s\n' "${GCC_EXEC_PREFIX:-<unset>}"
printf 'COMPILER_PATH=%s\n' "${COMPILER_PATH:-<unset>}"
printf 'LIBRARY_PATH=%s\n' "${LIBRARY_PATH:-<unset>}"
printf 'RUSTFLAGS=%s\n' "${RUSTFLAGS:-<unset>}"
printf 'CFLAGS=%s\n' "${CFLAGS:-<unset>}"
printf 'CXXFLAGS=%s\n' "${CXXFLAGS:-<unset>}"
printf 'CC=%s\n' "${CC:-<unset>}"
printf 'CXX=%s\n' "${CXX:-<unset>}"

section "Linker files and symlinks"
for file in /usr/bin/ld /usr/bin/ld.bfd /usr/bin/ld.gold /usr/bin/x86_64-linux-gnu-ld /usr/bin/collect2 /usr/bin/gcc /usr/bin/g++; do
    if [[ -e "$file" || -L "$file" ]]; then ls -l "$file"; else printf 'MISSING %s\n' "$file"; fi
done
if command -v dpkg-query >/dev/null 2>&1; then
    gcc_major="$(gcc -dumpversion 2>/dev/null | cut -d. -f1 || true)"
    packages=(binutils binutils-common gcc)
    if [[ -n "$gcc_major" ]]; then packages+=("gcc-$gcc_major"); fi
    dpkg-query -W -f='${binary:Package} ${Version} ${Status}\n' "${packages[@]}" 2>&1 || true
fi

section "GCC toolchain resolution"
if command -v gcc >/dev/null 2>&1; then
    gcc --version | head -n 2
    printf 'target: '; gcc -dumpmachine
    printf 'collect2: '; gcc -print-prog-name=collect2
    printf 'ld: '; gcc -print-prog-name=ld
    printf 'ld with -B/usr/bin/: '; gcc -B/usr/bin/ -print-prog-name=ld
    printf '\nGCC search directories:\n'
    gcc -print-search-dirs
    printf '\nGCC specs linker entries:\n'
    gcc -dumpspecs 2>/dev/null | grep -E '^\*(linker|link_command):' || true
    printf '\nGCC verbose link trace:\n'
    tmpdir="$(mktemp -d)"
    trap 'rm -rf "$tmpdir"' EXIT
    printf 'int main(void) { return 0; }\n' > "$tmpdir/probe.c"
    if gcc -v "$tmpdir/probe.c" -o "$tmpdir/probe" >"$tmpdir/gcc.stdout" 2>"$tmpdir/gcc.stderr"; then
        printf 'C LINK: PASS\n'
    else
        printf 'C LINK: FAIL (exit %s)\n' "$?"
    fi
    grep -E 'collect2|(^| )ld([ .]|$)|cannot find|error:' "$tmpdir/gcc.stderr" || cat "$tmpdir/gcc.stderr"
else
    printf 'GCC unavailable; C link probe skipped.\n'
fi

section "Rust toolchain"
if command -v rustc >/dev/null 2>&1; then rustc -Vv; fi
if command -v cargo >/dev/null 2>&1; then cargo -V; fi
if command -v rustc >/dev/null 2>&1 && command -v cargo >/dev/null 2>&1 && command -v gcc >/dev/null 2>&1; then
    tmpdir="${tmpdir:-$(mktemp -d)}"
    trap 'rm -rf "$tmpdir"' EXIT
    mkdir -p "$tmpdir/rust-probe/src"
    cat > "$tmpdir/rust-probe/Cargo.toml" <<'TOML'
[package]
name = "riceshower-linker-probe"
version = "0.1.0"
edition = "2021"
TOML
    printf 'fn main() { println!("rust-link-ok"); }\n' > "$tmpdir/rust-probe/src/main.rs"
    printf 'Rust linker probe: '
    if (cd "$tmpdir/rust-probe" && cargo build -vv); then
        printf 'PASS\n'
    else
        printf 'FAIL\n'
    fi
else
    printf 'Rust linker probe skipped (rustc/cargo/gcc missing).\n'
fi

section "Build-related environment"
env | sort | grep -E '^(PATH|CC|CXX|CFLAGS|CXXFLAGS|CPPFLAGS|LDFLAGS|RUSTFLAGS|CARGO_|RUSTC_|GCC_EXEC_PREFIX|COMPILER_PATH|LIBRARY_PATH|PKG_CONFIG)' || true

section "End"
printf 'Diagnostic completed. No system configuration was changed.\n'
