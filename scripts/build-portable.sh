#!/usr/bin/env bash
set -euo pipefail

repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
image=${CODEXPILOT_BUILD_IMAGE:-public.ecr.aws/docker/library/rust:1.89.0-slim-bullseye@sha256:a7a758a6c8493b507a3d75fa4dc3f41e2902f8f2eeb124ae5527df3d625539e6}
target_dir=${CODEXPILOT_TARGET_DIR:-$repo/target-portable}
baseline=${CODEXPILOT_GLIBC_BASELINE:-2.31}
source_dir=${1:-$repo}
commit=${2:-$(git -C "$repo" rev-parse HEAD)}
[[ "$commit" =~ ^[0-9a-f]{40}$ ]] || exit 2
if (($# == 0)); then
    snapshot=$(mktemp -d)
    trap 'rm -rf "$snapshot"' EXIT
    git -C "$repo" archive "$commit" | tar -xf - -C "$snapshot"
    source_dir=$snapshot
fi

command -v docker >/dev/null || { echo "Docker is required for the portable build" >&2; exit 2; }
[[ "$(uname -m)" == "x86_64" ]] || { echo "portable Linux build currently requires an x86_64 host" >&2; exit 2; }

if [[ "${CODEXPILOT_SKIP_PULL:-0}" != 1 ]]; then
    docker pull "$image"
fi

mkdir -p "$target_dir"
target_dir=$(cd "$target_dir" && pwd)
docker run --rm \
    --network "${CODEXPILOT_BUILD_NETWORK:-default}" \
    --user "$(id -u):$(id -g)" \
    -e CARGO_TARGET_DIR=/target \
    -e CODEXPILOT_BUILD_COMMIT="$commit" \
    -e CARGO_HOME=/tmp/cargo \
    -v "$source_dir:/src:ro" \
    -v "$target_dir:/target" \
    -w /src \
    "$image" \
    cargo build --locked --release

binary="$target_dir/release/codexpilot"
"$repo/scripts/check-elf-compatibility.sh" "$binary" "$baseline"
"$binary" --version
[[ "$("$binary" release-id)" == "$commit" ]]
printf 'portable_binary=%s\n' "$binary"
