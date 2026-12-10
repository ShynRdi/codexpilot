#!/usr/bin/env bash
set -euo pipefail
archive=${1:?archive path required}; checksums=${2:?SHA256SUMS path required}; expected=$(awk -v name="$(basename "$archive")" '$2 == name || $2 == "*" name {print $1; exit}' "$checksums"); actual=$(sha256sum "$archive" | awk '{print $1}')
[[ "$expected" == "$actual" ]] || { echo "checksum mismatch" >&2; exit 1; }
expected_commit=${3:-}
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT; tar -xzf "$archive" -C "$tmp"; root=$(find "$tmp" -mindepth 1 -maxdepth 1 -type d | head -n1); test -x "$root/codexpilot" -a -f "$root/web/dist/index.html" -a -f "$root/VERSION" -a -f "$root/LICENSE" -a -f "$root/NOTICE"; "$root/codexpilot" --version; find "$root/web/dist" -type f -name '*.js' -print0 | xargs -0 -r -n1 node --check; ! find "$root" -type f \( -name 'config.json' -o -name '*.sqlite*' -o -name '*.pem' -o -name 'auth.json' \) | grep -q .; echo "release archive verified"
if [[ -f "$root/COMPONENTS.sha256" || -n "$expected_commit" ]]; then
    (cd "$root" && sha256sum -c COMPONENTS.sha256 --quiet)
    release_id=$(cat "$root/RELEASE_ID")
    [[ "$release_id" =~ ^[0-9a-f]{40}$ &&
        "$("$root/codexpilot" release-id)" == "$release_id" &&
        "$(cat "$root/web/dist/RELEASE_ID")" == "$release_id" &&
        "$release_id" == "${expected_commit:-$release_id}" ]] ||
        { echo "release source identity mismatch" >&2; exit 1; }
fi
