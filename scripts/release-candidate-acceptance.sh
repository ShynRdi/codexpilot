#!/usr/bin/env bash
set -Eeuo pipefail

# Isolated release-candidate gate. It never reads production configuration,
# credentials or native daemon state. Socket/browser gates may require the
# caller to run this script in an environment permitted to bind loopback.
repo=$(cd "$(dirname "$0")/.." && pwd)
report_dir=${CODEXPILOT_ACCEPTANCE_REPORT_DIR:-"$repo/release-acceptance-results/$(date -u +%Y%m%dT%H%M%SZ)"}
artifact=${CODEXPILOT_RELEASE_ARTIFACT:-}
checksums=${CODEXPILOT_RELEASE_CHECKSUMS:-}
tmp=$(mktemp -d "${TMPDIR:-/tmp}/codexpilot-rc.XXXXXX")
results="$report_dir/results.tsv"
overall=0
mkdir -p "$report_dir"
: > "$results"
cleanup() { rm -rf "$tmp"; }
trap cleanup EXIT

record() {
  local name=$1 status=$2 detail=$3
  printf '%s\t%s\t%s\n' "$name" "$status" "$detail" >> "$results"
  printf '%-28s %s\n' "$name" "$status"
  [[ "$status" == PASS ]] || overall=1
}

run_gate() {
  local name=$1; shift
  local log="$report_dir/$name.log"
  set +e
  (cd "$repo" && "$@") >"$log" 2>&1
  local code=$?
  set -e
  if ((code == 0)); then
    record "$name" PASS "$(tail -n 1 "$log" | tr '\t\n' '  ')"
  else
    record "$name" FAIL "exit=$code; see $log"
    return 0
  fi
}

run_gate_dir() {
  local name=$1 directory=$2
  shift 2
  local log="$report_dir/$name.log"
  set +e
  (cd "$directory" && "$@") >"$log" 2>&1
  local code=$?
  set -e
  if ((code == 0)); then
    record "$name" PASS "$(tail -n 1 "$log" | tr '\t\n' '  ')"
  else
    record "$name" FAIL "exit=$code; see $log"
    return 0
  fi
}

write_summary() {
  local commit
  commit=$(git -C "$repo" rev-parse HEAD)
  {
    printf '# Release candidate acceptance run\n\n'
    printf -- '- Commit: `%s`\n' "$commit"
    printf -- '- Report directory: `%s`\n' "$report_dir"
    printf -- '- Isolation: temporary configuration; no production state or credentials read\n\n'
    printf '| Gate | Result | Detail |\n| --- | --- | --- |\n'
    awk -F '\t' '{printf "| `%s` | %s | %s |\n", $1, $2, $3}' "$results"
  } > "$report_dir/summary.md"
}

if [[ "${CODEXPILOT_ACCEPTANCE_SELF_TEST:-}" == fail ]]; then
  run_gate intentional_failure bash -c 'exit 1'
  write_summary
  printf 'Release acceptance self-test report: %s\n' "$report_dir/summary.md"
  exit "$overall"
fi

run_gate rust_fmt cargo fmt --all -- --check
run_gate rust_check cargo check --locked
run_gate rust_clippy cargo clippy --locked --all-targets -- -D warnings
run_gate rust_tests cargo test --locked --lib --bins
run_gate acp_fixture cargo test --locked --test acp_runtime --test windows_transport
run_gate packaged_backend cargo test --locked --test universal_http -- --nocapture
run_gate_dir frontend_typecheck "$repo/web" "$repo/web/node_modules/.bin/tsc" --noEmit
run_gate_dir frontend_build "$repo/web" "$repo/web/node_modules/.bin/vite" build
run_gate_dir frontend_responsive "$repo/web" node scripts/responsive-regression.mjs
run_gate_dir frontend_push "$repo/web" node scripts/push-subscription-regression.mjs
run_gate_dir frontend_service_worker "$repo/web" node scripts/service-worker-regression.mjs

agents_config="$tmp/agents.json"
run_gate agent_detection env CODEXPILOT_AGENTS_CONFIG="$agents_config" cargo run --locked -- agents detect
run_gate agent_manifest_tests cargo test --locked --lib agent::tests::every_acp_manifest_maps_to_its_fixed_launch_arguments
run_gate connectivity_tests cargo test --locked --lib connectivity::

if [[ -n "$artifact" && -n "$checksums" ]]; then
  if [[ -f "$artifact" && -f "$checksums" ]]; then
    run_gate release_archive scripts/verify-release.sh "$artifact" "$checksums"
    run_gate fresh_install scripts/test-installer.sh "$artifact" "$checksums"
    run_gate glibc_portability bash -c 'stage=$(mktemp -d); trap "rm -rf \"$stage\"" EXIT; tar -xzf "$1" -C "$stage"; binary=$(find "$stage" -type f -name codexpilot -print -quit); scripts/check-elf-compatibility.sh "$binary" 2.31' bash "$artifact"
  else
    record release_archive NOT_TESTED "artifact or checksum path does not exist"
    record fresh_install NOT_TESTED "artifact or checksum path does not exist"
    record glibc_portability NOT_TESTED "artifact or checksum path does not exist"
  fi
else
  record release_archive NOT_TESTED "set CODEXPILOT_RELEASE_ARTIFACT and CODEXPILOT_RELEASE_CHECKSUMS for packaged gates"
  record fresh_install NOT_TESTED "set CODEXPILOT_RELEASE_ARTIFACT and CODEXPILOT_RELEASE_CHECKSUMS for packaged gates"
  record glibc_portability NOT_TESTED "set CODEXPILOT_RELEASE_ARTIFACT and CODEXPILOT_RELEASE_CHECKSUMS for packaged gates"
fi

if command -v cargo-audit >/dev/null 2>&1; then
  run_gate cargo_audit cargo audit --no-fetch --stale
else
  record cargo_audit NOT_TESTED "cargo-audit is not installed"
fi
if command -v cargo-deny >/dev/null 2>&1; then
  run_gate cargo_deny cargo deny check
else
  record cargo_deny NOT_TESTED "cargo-deny is not installed"
fi

write_summary
printf 'Release acceptance report: %s\n' "$report_dir/summary.md"
exit "$overall"
