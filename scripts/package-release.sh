#!/usr/bin/env bash
set -euo pipefail
version="1.0.0"; output="${1:-release-artifacts}"; target="${CODEXPILOT_TARGET:-$(uname -m)}"
case "$target" in x86_64|amd64) target_name=linux-x86_64;; aarch64|arm64) target_name=linux-aarch64;; *) echo "unsupported Linux architecture: $target" >&2; exit 2;; esac
repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd); mkdir -p "$output"
corepack npm --prefix "$repo/web" ci --ignore-scripts; corepack npm --prefix "$repo/web" run build; cargo build --locked --release --manifest-path "$repo/Cargo.toml"
stage=$(mktemp -d); trap 'rm -rf "$stage"' EXIT; root="$stage/codexpilot-v$version-$target_name"; mkdir -p "$root/web/dist" "$root/deploy" "$root/docs"
cp "$repo/target/release/codexpilot" "$root/"; cp -a "$repo/web/dist/." "$root/web/dist/"; cp "$repo/deploy/codexpilot-release.service" "$root/deploy/"; cp "$repo/README.md" "$root/README.md"; cp "$repo/docs/PLATFORM_SUPPORT.md" "$root/docs/PLATFORM_SUPPORT.md"; printf '%s\n' "$version" > "$root/VERSION"
tarball="$output/codexpilot-v$version-$target_name.tar.gz"; tar -czf "$tarball" -C "$stage" "$(basename "$root")"; (cd "$output" && sha256sum "$(basename "$tarball")" > SHA256SUMS)
printf 'artifact=%s\nsha256=%s\n' "$tarball" "$(awk '{print $1}' "$output/SHA256SUMS")"
