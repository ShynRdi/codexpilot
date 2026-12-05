#!/usr/bin/env bash
set -euo pipefail

binary=${1:?binary path required}
baseline=${2:-2.31}

[[ -x "$binary" ]] || { echo "binary is not executable: $binary" >&2; exit 2; }
command -v readelf >/dev/null || { echo "readelf is required for ELF compatibility checks" >&2; exit 2; }

interpreter=$(readelf -l "$binary" | sed -n 's/.*Requesting program interpreter: \([^]]*\).*/\1/p' | head -n1)
[[ "$interpreter" == "/lib64/ld-linux-x86-64.so.2" ]] || {
    echo "unsupported or unexpected ELF interpreter: ${interpreter:-missing}" >&2
    exit 1
}

required=$(readelf --version-info "$binary" 2>/dev/null \
    | grep -oE 'GLIBC_[0-9]+\.[0-9]+' \
    | sed 's/^GLIBC_//' \
    | sort -V \
    | tail -n1)
[[ -n "$required" ]] || { echo "no GLIBC requirements found" >&2; exit 1; }

if [[ "$(printf '%s\n' "$required" "$baseline" | sort -V | tail -n1)" != "$baseline" ]]; then
    echo "ELF_GLIBC=FAIL required=$required baseline=$baseline interpreter=$interpreter" >&2
    exit 1
fi

printf 'ELF_GLIBC=PASS required=%s baseline=%s interpreter=%s\n' \
    "$required" "$baseline" "$interpreter"
