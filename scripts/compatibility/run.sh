#!/usr/bin/env bash
set -Eeuo pipefail

repo=$(cd "$(dirname "$0")/../.." && pwd)
mode=full
artifact=
report_dir=
registry=${CODEXPILOT_REGISTRY_PREFIX:-public.ecr.aws/docker/library}
only_distro=
overall=0
runner_started_ms=$(date +%s%3N)

usage() {
  printf '%s\n' \
    'Usage: scripts/compatibility/run.sh [--mode binary|installer|browser|backend|unit|packaged-browser|full|complete]' \
    '       [--artifact ARCHIVE] [--distro debian-12-slim] [--registry PREFIX] [--report-dir DIR]'
}
dist_key() { printf '%s' "$1" | tr ':' '-'; }
escape_json() {
  local value=$1
  value=${value//\\/\\\\}
  value=${value//"/\\"}
  value=${value//$'\n'/ }
  value=${value//$'\r'/ }
  printf '%s' "$value"
}
record() {
  local id=$1 scope=$2 distribution=$3 image=$4 result=$5 detail=$6 mandatory=${7:-true} started_ms=${8:-$runner_started_ms}
  local now now_ms duration_ms detail_json
  now=$(date -u +%Y-%m-%dT%H:%M:%SZ)
  now_ms=$(date +%s%3N)
  duration_ms=$((now_ms - started_ms))
  detail_json=$(escape_json "$detail")
  local assertions='[]'
  [[ "$result" == PASS ]] && assertions='["command completed successfully"]'
  printf '{"id":"%s","scope":"%s","distribution":"%s","image":"%s","status":"%s","mandatory":%s,"detail":"%s","assertions":%s,"startedAt":"%s","durationMs":%s,"environment":{"distribution":"%s","image":"%s"}}\n' \
    "$id" "$scope" "$distribution" "$image" "$result" "$mandatory" "$detail_json" "$assertions" "$now" "$duration_ms" "$distribution" "$image" >> "$jsonl"
  if [[ "$result" != PASS ]]; then overall=1; fi
}

while (($#)); do
  case "$1" in
    --mode) mode=${2:?missing mode}; shift 2;;
    --artifact) artifact=${2:?missing artifact}; shift 2;;
    --distro) only_distro=${2:?missing distro}; shift 2;;
    --registry) registry=${2:?missing registry}; shift 2;;
    --report-dir) report_dir=${2:?missing report directory}; shift 2;;
    -h|--help) usage; exit 0;;
    *) usage >&2; exit 2;;
  esac
done
case "$mode" in binary|installer|browser|backend|unit|packaged-browser|full|complete) ;; *) usage >&2; exit 2;; esac
if [[ -n "$only_distro" ]]; then
  case "$only_distro" in
    debian-13-slim|debian-12-slim|debian-11-slim|ubuntu-26.04|ubuntu-24.04|ubuntu-22.04|ubuntu-20.04) ;;
    *) echo "unsupported distribution selection: $only_distro" >&2; exit 2;;
  esac
  if [[ "$mode" == full || "$mode" == complete ]]; then
    echo "--mode $mode requires the complete seven-distribution matrix; use --mode binary for one distribution" >&2
    exit 2
  fi
fi

[[ -n "$artifact" ]] || artifact=$(find "$repo/release-artifacts" -maxdepth 1 -type f -name 'codexpilot-v*-linux-x86_64.tar.gz' -print -quit 2>/dev/null || true)
if [[ "$mode" == binary || "$mode" == installer || "$mode" == packaged-browser || "$mode" == full || "$mode" == complete ]]; then
  [[ -f "$artifact" ]] || { echo 'candidate artifact required' >&2; exit 2; }
fi
[[ -n "$report_dir" ]] || report_dir="$repo/compatibility-results/$(date +%Y%m%d-%H%M%S)"
mkdir -p "$report_dir"
jsonl="$report_dir/results.jsonl"
: > "$jsonl"

resolve_image() {
  local image="$registry/$1"
  if docker image inspect "$image" >/dev/null 2>&1 || docker pull "$image" >/dev/null; then printf '%s\n' "$image"; fi
}

binary_matrix() {
  local distribution image key log result detail digest rc selected=0 failed=0 start_ms
  for distribution in debian:13-slim debian:12-slim debian:11-slim ubuntu:26.04 ubuntu:24.04 ubuntu:22.04 ubuntu:20.04; do
    key=$(dist_key "$distribution")
    [[ -z "$only_distro" || "$key" == "$only_distro" ]] || continue
    selected=1
    start_ms=$(date +%s%3N)
    image=$(resolve_image "$distribution" || true)
    if [[ -z "$image" ]]; then
      record "binary.matrix.$key" binary "$key" "" BLOCKED 'image unavailable through configured registry' false "$start_ms"
      failed=1
      continue
    fi
    digest=$(docker image inspect --format '{{index .RepoDigests 0}}' "$image" 2>/dev/null || true)
    log="$report_dir/$key.log"
    set +e
    docker run --rm --network none --cap-drop ALL --security-opt no-new-privileges --user 1000:1000 \
      -v "$(realpath "$artifact"):/input/artifact:ro" "$image" /bin/sh -c '
        set -eu
        cat /etc/os-release
        printf "ARCH=%s\\n" "$(uname -m)"
        printf "GLIBC=%s\\n" "$(getconf GNU_LIBC_VERSION 2>/dev/null || true)"
        mkdir -p /tmp/release
        tar -xzf /input/artifact -C /tmp/release
        bin=$(find /tmp/release -type f -name codexpilot -print -quit)
        test -n "$bin"
        ldd "$bin" || true
        "$bin" --version
        "$bin" --help >/dev/null
        echo BINARY_EXECUTION=PASS
      ' > "$log" 2>&1
    rc=$?
    set -e
    if ((rc == 0)) && grep -q '^BINARY_EXECUTION=PASS$' "$log"; then result=PASS; else result=FAIL; fi
    detail="${digest:-no-image-digest}"
    record "binary.matrix.$key" binary "$key" "$image" "$result" "$detail" false "$start_ms"
    [[ "$result" == PASS ]] || failed=1
  done
  if ((selected == 0)); then
    record binary.matrix binary matrix "" BLOCKED 'requested distribution was not found in the supported matrix' true "$runner_started_ms"
  elif ((failed == 0)); then
    record binary.matrix binary matrix "" PASS 'all selected Linux compatibility environments' true "$runner_started_ms"
  else
    record binary.matrix binary matrix "" FAIL 'one or more selected Linux compatibility environments failed' true "$runner_started_ms"
  fi
}

installer_checks() {
  local checksums lifecycle_args=() require_previous=0 start_ms previous_label
  start_ms=$(date +%s%3N)
  [[ "$mode" == full || "$mode" == complete ]] && require_previous=1
  previous_label=${CODEXPILOT_PREVIOUS_VERSION:-v1.0.1}
  checksums=$(dirname "$artifact")/SHA256SUMS
  if [[ ! -f "$checksums" ]]; then record installer.lifecycle installer local "" BLOCKED 'SHA256SUMS missing beside artifact' true "$start_ms"; return; fi
  lifecycle_args=("$artifact" "$checksums")
  if ((require_previous)); then
    if [[ ! -f "${CODEXPILOT_PREVIOUS_ARTIFACT:-}" || ! -f "${CODEXPILOT_PREVIOUS_CHECKSUMS:-}" ]]; then
      record installer.lifecycle installer local "" BLOCKED "previous ${previous_label} artifact and checksum are mandatory for this mode" true "$start_ms"
      return
    fi
    lifecycle_args+=("$CODEXPILOT_PREVIOUS_ARTIFACT" "$CODEXPILOT_PREVIOUS_CHECKSUMS")
  elif [[ -n "${CODEXPILOT_PREVIOUS_ARTIFACT:-}" || -n "${CODEXPILOT_PREVIOUS_CHECKSUMS:-}" ]]; then
    if [[ ! -f "${CODEXPILOT_PREVIOUS_ARTIFACT:-}" || ! -f "${CODEXPILOT_PREVIOUS_CHECKSUMS:-}" ]]; then
      record installer.lifecycle installer local "" BLOCKED 'previous artifact/checksum pair is incomplete' true "$start_ms"
      return
    fi
    lifecycle_args+=("$CODEXPILOT_PREVIOUS_ARTIFACT" "$CODEXPILOT_PREVIOUS_CHECKSUMS")
  fi
  if "$repo/scripts/test-installer.sh" "$artifact" "$checksums" > "$report_dir/installer.log" 2>&1 && \
     "$repo/scripts/test-installer-lifecycle.sh" "${lifecycle_args[@]}" >> "$report_dir/installer.log" 2>&1; then
    record installer.lifecycle installer local "" PASS 'fresh repeat checksum lifecycle and rollback checks' true "$start_ms"
  else
    record installer.lifecycle installer local "" FAIL 'installer.log contains the failed assertion' true "$start_ms"
  fi
}

browser_checks() {
  local log="$report_dir/browser.log" failed=0
  if ! corepack npm --prefix "$repo/web" ci --ignore-scripts > "$log" 2>&1; then
    for id in browser.push browser.service-worker browser.responsive; do record "$id" browser local "" BLOCKED 'frontend dependencies could not be installed' true; done
    return
  fi
  run_browser_test() {
    local id=$1 label=$2 start_ms
    shift 2
    start_ms=$(date +%s%3N)
    if "$@" >> "$log" 2>&1; then record "$id" browser local "" PASS "$label" true "$start_ms"; else record "$id" browser local "" FAIL "$label failed; see browser.log" true "$start_ms"; failed=1; fi
  }
  if ! corepack npm --prefix "$repo/web" run typecheck >> "$log" 2>&1 || ! corepack npm --prefix "$repo/web" run build >> "$log" 2>&1; then
    record browser.build browser local "" FAIL 'typecheck or production build failed; see browser.log' true
    failed=1
  else
    record browser.build browser local "" PASS 'typecheck and production build' true
  fi
  run_browser_test browser.push 'push regression' corepack npm --prefix "$repo/web" run test:push
  run_browser_test browser.service-worker 'service worker lifecycle' corepack npm --prefix "$repo/web" run test:service-worker
  run_browser_test browser.responsive 'responsive browser matrix' corepack npm --prefix "$repo/web" run test:responsive
  ((failed == 0)) || overall=1
}

backend_checks() {
  local log="$report_dir/backend.log" start_ms
  start_ms=$(date +%s%3N)
  if "$repo/scripts/compatibility/backend-integration.sh" --artifact "$artifact" --report-dir "$report_dir" > "$log" 2>&1; then
    for id in backend.auth backend.core backend.productivity; do record "$id" backend isolated "" PASS 'actual packaged executable against deterministic mock daemon' true "$start_ms"; done
  else
    for id in backend.auth backend.core backend.productivity; do record "$id" backend isolated "" FAIL 'packaged backend assertion failed; see backend.log' true "$start_ms"; done
  fi
}

unit_checks() {
  local log="$report_dir/rust-unit.log" start_ms
  start_ms=$(date +%s%3N)
  if cargo test --all-targets > "$log" 2>&1; then
    for id in unit.security unit.native unit.telemetry unit.productivity; do record "$id" unit local "" PASS 'cargo test --all-targets' true "$start_ms"; done
  else
    for id in unit.security unit.native unit.telemetry unit.productivity; do record "$id" unit local "" FAIL 'cargo test --all-targets failed; see rust-unit.log' true "$start_ms"; done
  fi
}

packaged_browser_checks() {
  local log="$report_dir/packaged-browser.log" result_file="$report_dir/browser-e2e/browser-e2e-results.json"
  node "$repo/scripts/compatibility/browser-e2e.mjs" --artifact "$artifact" --report-dir "$report_dir/browser-e2e" > "$log" 2>&1 || true
  if [[ -f "$result_file" ]]; then
    node --input-type=module -e 'import {readFile,appendFile} from "node:fs/promises"; const r=JSON.parse(await readFile(process.argv[1],"utf8")); for (const t of r.tests) await appendFile(process.argv[2], JSON.stringify(t)+"\n");' "$result_file" "$jsonl"
    if ! node --input-type=module -e 'import {readFile} from "node:fs/promises"; const r=JSON.parse(await readFile(process.argv[1],"utf8")); if ((r.tests || []).some((test) => test.status !== "PASS")) process.exit(1);' "$result_file"; then overall=1; fi
  else
    record browser.packaged browser isolated "" FAIL 'packaged browser harness failed before producing evidence' true
  fi
}

case "$mode" in
  binary) binary_matrix;;
  installer) installer_checks;;
  browser) browser_checks;;
  backend) backend_checks;;
  unit) unit_checks;;
  packaged-browser) packaged_browser_checks;;
  full) binary_matrix; installer_checks; browser_checks; backend_checks;;
  complete) unit_checks; binary_matrix; installer_checks; browser_checks; backend_checks; packaged_browser_checks;;
esac

node "$repo/scripts/compatibility/aggregate-results.mjs" --jsonl "$jsonl" --artifact "$artifact" --output "$report_dir/executable-results.json" > "$report_dir/aggregate.log"
node "$repo/scripts/compatibility/render-results.mjs" --results "$report_dir/executable-results.json" --report-dir "$report_dir"
if [[ "$mode" == complete ]]; then
  if ! node "$repo/scripts/compatibility/capability-report.mjs" --matrix "$repo/tests/acceptance/capability-matrix.json" --definitions "$repo/tests/acceptance/test-definitions.json" --results "$report_dir/executable-results.json" --report-dir "$report_dir/capabilities"; then overall=1; fi
fi
printf 'Results: %s\n' "$report_dir/executable-results.json"
printf 'Overall: %s\n' "$([[ $overall == 0 ]] && echo PASS || echo FAIL)"
exit "$overall"
