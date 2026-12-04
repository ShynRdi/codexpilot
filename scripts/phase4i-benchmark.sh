#!/usr/bin/env bash
set -euo pipefail

# Reproducible local quality-gate measurements. This intentionally exercises
# isolated build/test work rather than load-testing the native Codex daemon.
runs="${BENCH_RUNS:-3}"
if ! [[ "$runs" =~ ^[1-9][0-9]*$ ]]; then
  echo "BENCH_RUNS must be a positive integer" >&2
  exit 2
fi

repo_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_dir"

echo "phase4i benchmark environment"
printf 'rust='; rustc --version
printf 'node='; node --version
printf 'runs=%s\n' "$runs"

for run in $(seq 1 "$runs"); do
  /usr/bin/time -f "rust_lib_test run=$run seconds=%e max_rss_kb=%M" \
    cargo test --locked --lib --quiet
done

for run in $(seq 1 "$runs"); do
  /usr/bin/time -f "frontend_build run=$run seconds=%e max_rss_kb=%M" \
    corepack npm --prefix web run build >/dev/null
done

for asset in web/public/*.js web/dist/*.js; do
  node --check "$asset"
done
echo "public_javascript_syntax=pass"
