#!/usr/bin/env bash
set -euo pipefail
archive=${1:?archive path required}; checksums=${2:?SHA256SUMS path required}; root=$(mktemp -d); trap 'rm -rf "$root"' EXIT; scripts_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
"$scripts_dir/install.sh" --artifact "$archive" --checksums "$checksums" --prefix "$root/opt" --bin-dir "$root/bin" --service-dir "$root/service" --no-service
version_path=$(tar -tzf "$archive" | awk -F/ '$NF == "VERSION" {print; found=1} END {if (!found) exit 1}')
version=$(tar -xOf "$archive" "$version_path")
"$root/bin/codexpilot" --version | grep -q "codexpilot $version"
if [[ -f "$root/opt/current/COMPONENTS.sha256" ]]; then
  release_id=$("$root/bin/codexpilot" release-id)
  "$scripts_dir/verify-release.sh" "$archive" "$checksums" "$release_id"
  if "$scripts_dir/verify-release.sh" "$archive" "$checksums" stale; then
    echo "stale release identity was accepted" >&2
    exit 1
  fi
  mkdir "$root/stale"
  tar -xzf "$archive" -C "$root/stale"
  for package in "$root/stale/"*/; do
    printf '\n<!-- stale build -->\n' >> "$package/web/dist/index.html"
  done
  stale_archive="$root/stale.tar.gz"
  tar -czf "$stale_archive" -C "$root/stale" .
  sha256sum "$stale_archive" | sed 's@  .*/@  @' > "$root/stale.sha256"
  if "$scripts_dir/install.sh" --artifact "$stale_archive" --checksums "$root/stale.sha256" --prefix "$root/opt" --bin-dir "$root/bin" --service-dir "$root/service" --no-service; then
    echo "stale frontend was accepted" >&2
    exit 1
  fi
fi
"$scripts_dir/install.sh" --artifact "$archive" --checksums "$checksums" --prefix "$root/opt" --bin-dir "$root/bin" --service-dir "$root/service" --no-service
bad="$root/bad"; awk '{first=substr($1,1,1); replacement=(first == "0" ? "1" : "0"); print replacement substr($1,2), $2}' "$checksums" > "$bad"; if "$scripts_dir/install.sh" --artifact "$archive" --checksums "$bad" --prefix "$root/bad-install" --bin-dir "$root/bad-bin" --no-service; then echo "invalid checksum was accepted" >&2; exit 1; fi; echo "fresh, repeat and invalid-checksum installer checks passed"
