#!/bin/sh
set -eu

repo_root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
bootstrap="$repo_root/scripts/bootstrap-rust.sh"

[ -f "$bootstrap" ] || {
    printf 'installer Rust bootstrap helper is missing or not executable\n' >&2
    exit 1
}
grep -Fq 'bootstrap-rust.sh' "$repo_root/install.sh" || {
    printf 'install.sh does not invoke the Rust bootstrap helper\n' >&2
    exit 1
}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
mkdir -p "$tmp/home" "$tmp/bin"

cat > "$tmp/bin/curl" <<'MOCK'
#!/bin/sh
set -eu
output=
while [ "$#" -gt 0 ]; do
    case "$1" in
        --output|-o)
            output=$2
            shift 2
            ;;
        *)
            shift
            ;;
    esac
done
[ -n "$output" ] || exit 2
printf 'downloaded rustup installer\n' >> "$HOME/curl-calls"
cat > "$output" <<'INSTALLER'
#!/bin/sh
set -eu
[ "${1:-}" = "-y" ]
case " $* " in
    *" --profile minimal "*) ;;
    *) exit 3 ;;
esac
case " $* " in
    *" --default-toolchain stable "*) ;;
    *) exit 4 ;;
esac
printf 'Rust is installed now. Great!\nTo get started you may need to restart your current shell.\n'
mkdir -p "$CARGO_HOME/bin"
cat > "$CARGO_HOME/bin/cargo" <<'TOOL'
#!/bin/sh
printf '%s\n' 'cargo 1.88.0 (bootstrap test)'
TOOL
cat > "$CARGO_HOME/bin/rustc" <<'TOOL'
#!/bin/sh
printf '%s\n' 'rustc 1.88.0 (bootstrap test)'
TOOL
cat > "$CARGO_HOME/bin/rustup" <<'TOOL'
#!/bin/sh
printf '%s\n' 'rustup 1.28.0 (bootstrap test)'
TOOL
chmod +x "$CARGO_HOME/bin/cargo" "$CARGO_HOME/bin/rustc" "$CARGO_HOME/bin/rustup"
printf 'installed\n' >> "$HOME/rustup-install-calls"
INSTALLER
chmod +x "$output"
MOCK
chmod +x "$tmp/bin/curl"

export HOME="$tmp/home"
export CARGO_HOME="$HOME/.cargo"
export RUSTUP_HOME="$HOME/.rustup"
export PATH="$tmp/bin:/usr/bin:/bin"

cargo_path=$(bash "$bootstrap")
[ "$cargo_path" = "$CARGO_HOME/bin/cargo" ] || {
    printf 'unexpected Cargo path: %s\n' "$cargo_path" >&2
    exit 1
}
"$cargo_path" --version | grep -Fq 'cargo 1.88.0'
"$CARGO_HOME/bin/rustc" --version | grep -Fq 'rustc 1.88.0'

second_path=$(bash "$bootstrap")
[ "$second_path" = "$cargo_path" ]
[ "$(wc -l < "$HOME/curl-calls")" -eq 1 ]
[ "$(wc -l < "$HOME/rustup-install-calls")" -eq 1 ]

printf 'fresh-system Rust bootstrap and idempotency checks passed\n'
