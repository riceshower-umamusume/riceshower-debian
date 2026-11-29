#!/usr/bin/env bash
set -Eeuo pipefail
# shellcheck source=/dev/null

# Method 2: replace Debian archive sources with the sid codename, apt update,
# apt full-upgrade, reboot, verify. Sid is the codename of unstable; no -security suite.

usage() {
  cat <<'USAGE'
Usage: sudo ./scripts/upgrade-to-sid.sh [--yes] [--reboot] [--dry-run]

Converts a Debian stable/testing install to Debian Sid.
USAGE
}

YES=0
REBOOT=0
DRY=0
for arg in "$@"; do
  case "$arg" in
    --yes|-y) YES=1 ;;
    --reboot) REBOOT=1 ;;
    --dry-run) DRY=1 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown argument: $arg" >&2; usage >&2; exit 2 ;;
  esac
done

# shellcheck disable=SC1091
source /etc/os-release
if [[ ${ID:-} != debian ]]; then
  echo "not Debian: ID=${ID:-unknown}" >&2
  exit 1
fi

if [[ ${VERSION_CODENAME:-} == sid || ${VERSION_CODENAME:-} == unstable ]]; then
  echo "already running Debian Sid; refusing to rewrite APT sources or run apt full-upgrade"
  exit 0
fi

is_debian_source() {
  local base
  base=$(basename "$1")
  [[ $base == debian*.sources || $base == debian*.list ]] && return 0
  grep -qE 'deb\\.debian\\.org|security\\.debian\\.org|ftp\\.debian\\.org' "$1"
}

has_active_debian_source() {
  local file=$1
  if [[ $file == *.sources ]]; then
    awk '
      function finish_stanza() {
        if (has_debian_uri && !disabled) found=1
        has_debian_uri=0
        disabled=0
        in_uris=0
      }
      /^[[:space:]]*#/ { next }
      /^[[:space:]]*$/ { finish_stanza(); next }
      {
        lower=tolower($0)
        if (lower ~ /^enabled:[[:space:]]*no([[:space:]]|$)/) {
          disabled=1
          next
        }
        if (lower ~ /^uris:[[:space:]]*/) {
          value=$0
          sub(/^[^:]*:/, "", value)
          if (tolower(value) ~ /debian\\.org/) has_debian_uri=1
          in_uris=1
          next
        }
        if ($0 ~ /^[[:space:]]/) {
          if (in_uris && lower ~ /debian\\.org/) has_debian_uri=1
          next
        }
        in_uris=0
      }
      END {
        finish_stanza()
        exit !found
      }
    ' "$file"
  else
    grep -qE '^[[:space:]]*deb(-src)?[[:space:]].*(deb\\.debian\\.org|security\\.debian\\.org|ftp\\.debian\\.org)' "$file"
  fi
}


has_deb822_suite() {
  local file=$1 pattern=$2
  awk -v pattern="$pattern" '
    function finish_stanza() {
      if (suite_match && !disabled) found=1
      suite_match=0
      disabled=0
      in_suites=0
    }
    /^[[:space:]]*#/ { next }
    /^[[:space:]]*$/ { finish_stanza(); next }
    {
      lower=tolower($0)
      if (lower ~ /^enabled:[[:space:]]*no([[:space:]]|$)/) {
        disabled=1
        next
      }
      if (lower ~ /^suites:[[:space:]]*/) {
        value=$0
        sub(/^[^:]*:/, "", value)
        if (tolower(value) ~ pattern) suite_match=1
        in_suites=1
        next
      }
      if ($0 ~ /^[[:space:]]/) {
        if (in_suites && lower ~ pattern) suite_match=1
        next
      }
      in_suites=0
    }
    END {
      finish_stanza()
      exit !found
    }
  ' "$file"
}

has_sid_source() {
  has_deb822_suite "$1" '(^|[[:space:]])(sid|unstable)([[:space:]]|$)' && return 0
  grep -qE '^[[:space:]]*deb[[:space:]].*[[:space:]](sid|unstable)([[:space:]]|$)' "$1"
}

has_stable_source() {
  has_deb822_suite "$1" '(^|[[:space:]])(trixie|bookworm|bullseye|stable|testing|forky)([[:space:]]|$)' && return 0
  grep -qE '^[[:space:]]*deb[[:space:]].*[[:space:]](trixie|bookworm|bullseye|stable|testing|forky)([[:space:]]|$)' "$1"
}

sid_only=1
sid_source_seen=0
debian_source_seen=0
for file in /etc/apt/sources.list /etc/apt/sources.list.d/*.sources /etc/apt/sources.list.d/*.list; do
  [[ -f $file ]] || continue
  is_debian_source "$file" || continue
  has_active_debian_source "$file" || continue
  debian_source_seen=1
  if has_sid_source "$file"; then
    sid_source_seen=1
  fi
  if ! has_sid_source "$file" || has_stable_source "$file"; then
    sid_only=0
  fi
done

# Active Debian APT suites are authoritative: Testing and Sid can share the
# same VERSION_CODENAME, PRETTY_NAME and /etc/debian_version (e.g. forky/sid).
# Never full-upgrade when Debian sources already target Sid.
if [[ $sid_source_seen -eq 1 ]] && [[ $sid_only -eq 1 ]]; then
  echo "Debian APT sources already target Sid; refusing to run apt full-upgrade"
  exit 0
fi
if [[ $sid_source_seen -eq 1 ]] && [[ $sid_only -eq 0 ]]; then
  echo "mixed Debian Sid and non-Sid APT sources detected; refusing automatic conversion" >&2
  echo "review /etc/apt/sources.list and /etc/apt/sources.list.d/ manually" >&2
  exit 1
fi

# If no Debian APT source can identify the installed suite, use only an
# unambiguous OS codename. The shared forky/sid label is not enough by itself.
if [[ $debian_source_seen -eq 0 ]]; then
  if [[ ${PRETTY_NAME:-} =~ (^|[^[:alnum:]])sid([^[:alnum:]]|$) ]] \
    || { [[ -r /etc/debian_version ]] && grep -qiE '(^|[/[:space:]])sid([/[:space:]]|$)' /etc/debian_version; }; then
    echo "cannot distinguish Sid from Testing without active Debian APT sources; refusing full-upgrade" >&2
    exit 1
  fi
fi
case ${VERSION_CODENAME:-} in
  trixie|bookworm|stable|forky|testing|sid|unstable) ;;
  *)
    echo "unsupported Debian codename: ${VERSION_CODENAME:-unknown}" >&2
    exit 1
    ;;
esac

if [[ $DRY -eq 1 ]]; then
  echo "dry-run: $PRETTY_NAME"
  echo "would back up Debian source files to /var/backups/upgrade-to-sid-<timestamp>"
  echo "would write deb http://deb.debian.org/debian sid in /etc/apt/sources.list"
  echo "would clean Debian sources from /etc/apt/sources.list.d"
  echo "would run: apt-get update && apt-get -y full-upgrade"
  echo "would verify /etc/debian_version contains sid"
  exit 0
fi

if [[ ${EUID} -ne 0 ]]; then
  exec sudo -- "$0" "$@"
fi

if [[ $YES -eq 0 ]]; then
  echo "About to convert $PRETTY_NAME to Debian Sid."
  echo "This is one-way and can leave the system unbootable. Back up /home and data."
  read -r -p "Type YES to continue: " reply
  [[ $reply == YES ]] || { echo "aborted"; exit 1; }
fi

stamp=$(date +%Y%m%d-%H%M%S)
backup=/var/backups/upgrade-to-sid-$stamp
install -d -m 700 "$backup"
echo "backup: $backup"

disable_debian_sources() {
  local file base
  for file in /etc/apt/sources.list /etc/apt/sources.list.d/*.sources /etc/apt/sources.list.d/*.list; do
    [[ -f $file ]] || continue
    is_debian_source "$file" || continue

    # A previous cleanup pass must never remove the Sid source we just wrote.
    # Keep Sid-only entries; remove Stable/mixed Debian entries as before.
    if has_sid_source "$file" && ! has_stable_source "$file"; then
      echo "preserved Sid source: $file"
      continue
    fi

    base=$(basename "$file")
    install -m 600 "$file" "$backup/$base"
    rm -f "$file"
    echo "disabled: $file"
  done
}

write_sid_source() {
  cat > /etc/apt/sources.list <<'SOURCES'
# Debian Sid; third-party sources stay in /etc/apt/sources.list.d/
deb http://deb.debian.org/debian sid main contrib non-free non-free-firmware
SOURCES
  chmod 644 /etc/apt/sources.list
}

disable_debian_sources
write_sid_source

export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get -y full-upgrade \
  -o Dpkg::Options::=--force-confdef \
  -o Dpkg::Options::=--force-confold

# A package or cloud-init may recreate a stable sources file during the upgrade.
# Cleanup must preserve Sid-only entries and restore the canonical source if needed.
disable_debian_sources
if [[ ! -f /etc/apt/sources.list ]] \
  || ! has_sid_source /etc/apt/sources.list \
  || has_stable_source /etc/apt/sources.list; then
  echo "restoring canonical Debian Sid source after upgrade cleanup"
  write_sid_source
fi
apt-get update
apt-get -y full-upgrade \
  -o Dpkg::Options::=--force-confdef \
  -o Dpkg::Options::=--force-confold

# shellcheck disable=SC1091
source /etc/os-release
if [[ ${VERSION_CODENAME:-} != sid ]] \
  && ! grep -qiE '\bsid\b' /etc/debian_version; then
  echo "upgrade finished but neither VERSION_CODENAME nor /etc/debian_version indicates Sid" >&2
  echo "VERSION_CODENAME=${VERSION_CODENAME:-unknown} debian_version=$(cat /etc/debian_version)" >&2
  echo "source backup: $backup" >&2
  exit 1
fi

echo "Debian Sid is active: $(cat /etc/debian_version)"
echo "sources backup: $backup"
if [[ $REBOOT -eq 1 ]]; then
  echo "rebooting into Sid"
  reboot
else
  echo "reboot to load the Sid kernel: sudo reboot"
fi
