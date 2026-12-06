#!/usr/bin/env bash
set -Eeuo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPT="$ROOT/scripts/install-twindesk-fullkvm.sh"

grep -Fq 'TWINDESK_EDITION=full-kvm npm run dist' "$SCRIPT" || {
  echo "FAIL: TwinDesk must build the upstream Full KVM edition" >&2
  exit 1
}
if ! grep -Fq 'npm ci --allow-git=all' "$SCRIPT" || {
  echo "FAIL: npm 12 blocks the pinned upstream Electron node-gyp git dependency unless explicitly allowed" >&2
  exit 1
}
grep -Fq 'validate_git_dependencies' "$SCRIPT" || {
  echo "FAIL: git dependencies must be checked against the pinned upstream allowlist before npm is allowed to fetch them" >&2
  exit 1
}
grep -Fq 'npm --prefix' "$SCRIPT" || ! grep -Fq 'ci --no-audit --no-fund' "$SCRIPT"; then
  echo "FAIL: TwinDesk dependencies must be installed from its lockfile" >&2
  exit 1
fi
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
grep -Fq 'Node.js 18 or newer is required' "$SCRIPT" || {
  echo "FAIL: TwinDesk Node.js runtime requirement must be checked before build" >&2
  exit 1
}
grep -Fq 'rev-parse HEAD' "$SCRIPT" || {
  echo "FAIL: source commit must be recorded for build diagnostics" >&2
  exit 1
}
grep -Fq 'libpam0g-dev' "$SCRIPT" || {
  echo "FAIL: missing PAM headers required by Full KVM biometric helper" >&2
  exit 1
}
grep -Fq 'The Full KVM service is NOT enabled automatically' "$SCRIPT" || {
  echo "FAIL: privileged Full KVM service must remain opt-in" >&2
  exit 1
}

output="$(bash "$SCRIPT" --dry-run)"
grep -Fq 'TWINDESK_EDITION=full-kvm npm run dist' <<<"$output" || {
  echo "FAIL: dry-run does not describe Full KVM build" >&2
  exit 1
}
grep -Fq 'service disabled' <<<"$output" || {
  echo "FAIL: dry-run must state that privileged service remains disabled" >&2
  exit 1
}
echo "twindesk-fullkvm-build: ok"
