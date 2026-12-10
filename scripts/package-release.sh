#!/usr/bin/env bash
set -euo pipefail

repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
output=${1:-release-artifacts}
commit=$(git -C "$repo" rev-parse HEAD)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
source_dir="$stage/source"
mkdir "$source_dir"
git -C "$repo" archive "$commit" | tar -xf - -C "$source_dir"
repo=$source_dir
version=${CODEXPILOT_VERSION:-$(sed -n '/^\[package\]/,/^\[/ s/^version = "\([^"]*\)"/\1/p' "$repo/Cargo.toml" | head -n1)}
web_version=$(node -p "require('$repo/web/package.json').version")
host_os=$(uname -s)
target=${CODEXPILOT_TARGET:-$(uname -m)}
glibc_baseline=${CODEXPILOT_GLIBC_BASELINE:-2.31}

[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.-]+)?$ ]] || { echo "invalid Cargo version: $version" >&2; exit 2; }
[[ "$web_version" == "$version" ]] || { echo "frontend version $web_version does not match Cargo version $version" >&2; exit 1; }

if [[ "$host_os" == Darwin ]]; then
    case "$target" in
        x86_64|amd64) target_name=macos-x86_64;;
        aarch64|arm64) target_name=macos-aarch64;;
        *) echo "unsupported macOS architecture: $target" >&2; exit 2;;
    esac
else
    case "$target" in
        x86_64|amd64) target_name=linux-x86_64;;
        aarch64|arm64) target_name=linux-aarch64;;
        *) echo "unsupported Linux architecture: $target" >&2; exit 2;;
    esac
fi

[[ -z "${CODEXPILOT_BINARY:-}" ]] || { echo "packaging requires a binary built from its source snapshot" >&2; exit 2; }
target_dir=${CODEXPILOT_TARGET_DIR:-$stage/target}
binary="$target_dir/release/codexpilot"
if [[ "$host_os" != Darwin && "${CODEXPILOT_BUILD_MODE:-host}" == portable ]]; then
    CODEXPILOT_TARGET_DIR="$target_dir" "$repo/scripts/build-portable.sh" "$repo" "$commit"
else
    CODEXPILOT_BUILD_COMMIT="$commit" cargo build --locked --release --manifest-path "$repo/Cargo.toml" --target-dir "$target_dir"
fi
[[ -x "$binary" ]] || { echo "release binary is missing or not executable: $binary" >&2; exit 1; }
[[ "$("$binary" release-id)" == "$commit" ]] || { echo "binary source identity mismatch" >&2; exit 1; }

corepack npm --prefix "$repo/web" ci --ignore-scripts
corepack npm --prefix "$repo/web" run build
mkdir -p "$output"
root="$stage/codexpilot-v$version-$target_name"
mkdir -p "$root/web/dist" "$root/deploy" "$root/docs" "$root/scripts"
cp "$binary" "$root/codexpilot"
cp -a "$repo/web/dist/." "$root/web/dist/"
cp "$repo/deploy/codexpilot-release.service" "$root/deploy/"
cp "$repo/LICENSE" "$root/LICENSE"
cp "$repo/NOTICE" "$root/NOTICE"
cp "$repo/README.md" "$root/README.md"
cp "$repo/docs/PLATFORM_SUPPORT.md" "$root/docs/PLATFORM_SUPPORT.md"
cp "$repo/docs/RELEASE_NOTES_v$version.md" "$root/docs/RELEASE_NOTES_v$version.md"
cp "$repo/docs/THIRD_PARTY_NOTICES.md" "$root/docs/THIRD_PARTY_NOTICES.md"
cp "$repo/scripts/install.sh" "$repo/scripts/verify-release.sh" "$repo/scripts/check-elf-compatibility.sh" "$root/scripts/"
printf '%s\n' "$version" > "$root/VERSION"
printf '%s\n' "$commit" > "$root/RELEASE_ID"
printf '%s\n' "$commit" > "$root/web/dist/RELEASE_ID"
sed "s/codexpilot-shell-v16/codexpilot-shell-$commit/" "$root/web/dist/sw.js" > "$stage/sw.js"
mv "$stage/sw.js" "$root/web/dist/sw.js"
(
    cd "$root"
    find . -type f ! -name COMPONENTS.sha256 -print0 | sort -z | xargs -0 sha256sum
) > "$root/COMPONENTS.sha256"

if [[ "$host_os" == Linux && "$target_name" == linux-x86_64 ]] && command -v readelf >/dev/null; then
    "$repo/scripts/check-elf-compatibility.sh" "$root/codexpilot" "$glibc_baseline"
fi

tarball="$output/codexpilot-v$version-$target_name.tar.gz"
tar --sort=name --mtime='UTC 1970-01-01' --owner=0 --group=0 --numeric-owner \
    -C "$stage" -cf - "$(basename "$root")" | gzip -n > "$tarball"
(cd "$output" && sha256sum "$(basename "$tarball")" > SHA256SUMS)
digest=$(awk '{print $1}' "$output/SHA256SUMS")
size=$(stat -c '%s' "$tarball")
if [[ "$host_os" == Linux ]]; then
    printf '{"name":"codexpilot","version":"%s","target":"%s","artifact":"%s","sha256":"%s","sizeBytes":%s,"commit":"%s","license":"Apache-2.0","glibcBaseline":"%s"}\n' \
        "$version" "$target_name" "$(basename "$tarball")" "$digest" "$size" "$commit" "$glibc_baseline" \
        > "$output/release-manifest.json"
else
    printf '{"name":"codexpilot","version":"%s","target":"%s","artifact":"%s","sha256":"%s","sizeBytes":%s,"commit":"%s","license":"Apache-2.0"}\n' \
        "$version" "$target_name" "$(basename "$tarball")" "$digest" "$size" "$commit" \
        > "$output/release-manifest.json"
fi
printf 'artifact=%s\nsha256=%s\nmanifest=%s\n' "$tarball" "$digest" "$output/release-manifest.json"
