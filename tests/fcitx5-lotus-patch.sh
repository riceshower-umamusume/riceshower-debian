#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
script="$root/tests/fcitx5-lotus-source-build.sh"
patch="$root/tests/patches/fcitx5-lotus-runtime-safety.patch"

test -s "$patch" || {
  printf '%s\n' "Fcitx5 Lotus runtime-safety patch is missing" >&2
  exit 1
}
git apply --numstat "$patch" >/dev/null || {
  printf '%s\n' "Fcitx5 Lotus runtime-safety patch is not a valid Git patch" >&2
  exit 1
}
grep -Fq 'if (afterWords > before)' "$patch" || {
  printf '%s\n' "Runtime-safety patch must fail only on leaked descriptors, not descriptors closed during the test" >&2
  exit 1
}
grep -Fq 'if (afterProbe > before)' "$patch" || {
  printf '%s\n' "Runtime-safety patch must detect descriptor leaks without failing on a lower transient baseline" >&2
  exit 1
}
grep -Fq "git -C \"\$source_dir\" apply \"\$root/tests/patches/fcitx5-lotus-runtime-safety.patch\"" "$script" || {
  printf '%s\n' "Pinned Lotus source build must apply the reviewed test-only patch" >&2
  exit 1
}
if grep -Fq 'ctest --exclude-regex runtime_safety' "$script"; then
  printf '%s\n' "Runtime-safety test must not be skipped" >&2
  exit 1
fi
printf '%s\n' "Fcitx5 Lotus runtime-safety patch contract passed"
