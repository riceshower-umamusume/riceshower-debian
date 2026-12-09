#!/bin/sh
set -eu

repo_root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
checker="$repo_root/tests/profile-package-availability.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM

mkdir -p "$tmp/profiles" "$tmp/manifest/distros" "$tmp/bin"
cp "$checker" "$tmp/check.sh"

cat > "$tmp/bin/apt-cache" <<'MOCK'
#!/bin/sh
case "${1:-}" in
    pkgnames)
        printf '%s\n' fixture-base fixture-gaming fixture-terminal fixture-build-dep
        ;;
    show)
        exit 0
        ;;
    *)
        printf 'unexpected apt-cache invocation: %s\n' "$*" >&2
        exit 2
        ;;
esac
MOCK
chmod +x "$tmp/bin/apt-cache"

for profile in base gaming terminal; do
    cat > "$tmp/profiles/$profile.toml" <<EOF
packages = [
  "fixture-$profile",
]
EOF
done

cat > "$tmp/profiles/desktop.toml" <<'EOF'
packages = [
  "fixture-desktop-missing",
]
EOF

cat > "$tmp/manifest/distros/fixture.toml" <<'EOF'
[package_map]
build = "fixture-build-dep"
EOF

output="$(
    cd "$tmp"
    PATH="$tmp/bin:$PATH" sh "$tmp/check.sh" fixture 2>&1
)" && status=0 || status=$?

if [ "$status" -eq 0 ]; then
    printf 'expected the package checker to reject a missing package from an additional profile\n' >&2
    exit 1
fi

printf '%s\n' "$output" | grep -Fq 'package unavailable for fixture: fixture-desktop-missing' || {
    printf 'checker failed for an unexpected reason:\n%s\n' "$output" >&2
    exit 1
}

printf 'profile package availability regression passed\n'
