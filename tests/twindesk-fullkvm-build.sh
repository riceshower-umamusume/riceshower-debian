#!/usr/bin/env bash
set -Eeuo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPT="$ROOT/scripts/install-twindesk-fullkvm.sh"

grep -Fq "BUILD_TMP=\"\$HOME/.cache/noctalia-setup/tmp/twindesk-fullkvm\"" "$SCRIPT" || {
  echo "FAIL: TwinDesk build temporary files must use the RiceShower-managed cache" >&2
  exit 1
}
grep -Fq "check_build_storage \"\$BUILD_TMP\" 6" "$SCRIPT" || {
  echo "FAIL: TwinDesk build must preflight at least 6 GiB and inode capacity" >&2
  exit 1
}
grep -Fq 'CMAKE_BUILD_PARALLEL_LEVEL=8' "$SCRIPT" || {
  echo "FAIL: TwinDesk native build parallelism must be bounded" >&2
  exit 1
}
grep -Fq 'TWINDESK_EDITION=full-kvm npm run dist' "$SCRIPT" || {
  echo "FAIL: TwinDesk must build the upstream Full KVM edition" >&2
  exit 1
}
grep -Fq 'npm ci --allow-git=all --prefix' "$SCRIPT" || {
  echo "FAIL: npm 12 git access must be explicitly scoped to the TwinDesk install command" >&2
  exit 1
}
grep -Fq 'validate_git_dependencies' "$SCRIPT" || {
  echo "FAIL: git dependencies must be checked against the pinned upstream allowlist before npm is allowed to fetch them" >&2
  exit 1
}
grep -Fq '06b29aafb7708acef8b3669835c8a7857ebc92d2' "$SCRIPT" || {
  echo "FAIL: the expected Electron node-gyp commit must be pinned in the allowlist" >&2
  exit 1
}
grep -Fq 'npm run dist' "$SCRIPT" || {
  echo "FAIL: TwinDesk must use the upstream Linux packaging pipeline" >&2
  exit 1
}
if grep -Fq 'run build:helper' "$SCRIPT"; then
  echo "FAIL: duplicate helper build; upstream npm run dist already builds the helpers" >&2
  exit 1
fi
grep -Fq 'libxtst-dev' "$SCRIPT" || {
  echo "FAIL: missing XTest development headers required by upstream Linux helper" >&2
  exit 1
}
grep -Fq 'Node.js 22.12 or newer is required' "$SCRIPT" || {
  echo "FAIL: current upstream Electron requires Node.js 22.12 or newer" >&2
  exit 1
}
if grep -Eq 'apt-get install[^\n]*(nodejs|npm)|libpam0g-dev' "$SCRIPT"; then
  echo "FAIL: avoid Sid's broken npm dependency closure and do not require optional PAM headers" >&2
  exit 1
fi
grep -Fq 'SHASUMS256.txt' "$SCRIPT" || {
  echo "FAIL: downloaded Node.js runtime must be checksum-verified" >&2
  exit 1
}
grep -Fq 'rev-parse HEAD' "$SCRIPT" || {
  echo "FAIL: source commit must be recorded for build diagnostics" >&2
  exit 1
}
grep -Fq 'PAM development headers are unavailable; upstream will omit the optional biometric PAM module' "$SCRIPT" || {
  echo "FAIL: missing optional PAM support must be reported without blocking the Full KVM build" >&2
  exit 1
}
grep -Fq 'The Full KVM service is NOT enabled automatically' "$SCRIPT" || {
  echo "FAIL: privileged Full KVM service must remain opt-in" >&2
  exit 1
}

output="$(bash "$SCRIPT" --dry-run)"
grep -Fq 'validate the pinned git dependency allowlist' <<<"$output" || {
  echo "FAIL: dry-run does not describe dependency allowlist validation" >&2
  exit 1
}
grep -Fq 'TWINDESK_EDITION=full-kvm npm run dist' <<<"$output" || {
  echo "FAIL: dry-run does not describe Full KVM build" >&2
  exit 1
}
grep -Fq 'service disabled' <<<"$output" || {
  echo "FAIL: dry-run must state that privileged service remains disabled" >&2
  exit 1
}
echo "twindesk-fullkvm-build: ok"
