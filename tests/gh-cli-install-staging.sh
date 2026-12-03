#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
script="$root/tests/gh-cli-source-build.sh"

grep -Fq "make install prefix=\"\$stage/usr/local\"" "$script" || {
  printf '%s\n' "GitHub CLI must install into the temporary stage prefix, not /usr/local" >&2
  exit 1
}
if grep -Fq "DESTDIR=\"\$stage\" GOTOOLCHAIN=auto GH_VERSION=2.106.0 make install" "$script"; then
  printf '%s\n' "GitHub CLI Makefile install does not honor DESTDIR; do not use it" >&2
  exit 1
fi
grep -Fq "test -x \"\$stage/usr/local/bin/gh\"" "$script"
printf '%s\n' "GitHub CLI unprivileged staging contract passed"
