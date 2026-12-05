#!/usr/bin/env bash
set -euo pipefail
archive=${1:?archive path required}; checksums=${2:?SHA256SUMS path required}; root=$(mktemp -d); trap 'rm -rf "$root"' EXIT; scripts_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
"$scripts_dir/install.sh" --artifact "$archive" --checksums "$checksums" --prefix "$root/opt" --bin-dir "$root/bin" --service-dir "$root/service" --no-service
version=$(tar -tzf "$archive" | awk -F/ '$NF == "VERSION" {print; exit}' | xargs tar -xOf "$archive")
"$root/bin/codexpilot" --version | grep -q "codexpilot $version"
"$scripts_dir/install.sh" --artifact "$archive" --checksums "$checksums" --prefix "$root/opt" --bin-dir "$root/bin" --service-dir "$root/service" --no-service
bad="$root/bad"; cp "$checksums" "$bad"; sed -i 's/^[0-9a-f]/0/' "$bad"; if "$scripts_dir/install.sh" --artifact "$archive" --checksums "$bad" --prefix "$root/bad-install" --bin-dir "$root/bad-bin" --no-service; then echo "invalid checksum was accepted" >&2; exit 1; fi; echo "fresh, repeat and invalid-checksum installer checks passed"
