#!/usr/bin/env bash
set -Eeuo pipefail

repo=$(cd "$(dirname "$0")/../.." && pwd)
mode=full
artifact=
report_dir=
registry=$(printenv CODEXPILOT_REGISTRY_PREFIX || true)
only_distro=
[[ -n "$registry" ]] || registry=public.ecr.aws/docker/library

usage() {
  printf '%s\n' \
    'Usage: scripts/compatibility/run.sh [--mode binary|installer|browser|backend|full|complete]' \
    '       [--artifact ARCHIVE] [--distro debian-12-slim] [--registry PREFIX] [--report-dir DIR]'
}
dist_key() { printf '%s' "$1" | tr ':' '-'; }
record() {
  local scope=$1 distribution=$2 image=$3 result=$4 detail=$5
  printf '{"scope":"%s","distribution":"%s","image":"%s","result":"%s","detail":"%s"}\n' \
    "$scope" "$distribution" "$image" "$result" "$detail" >> "$json"
  printf '%s,%s,%s,%s,%s\n' "$scope" "$distribution" "$image" "$result" "$detail" >> "$csv"
}

while (($#)); do
  case "$1" in
    --mode) mode=$2; shift 2;;
    --artifact) artifact=$2; shift 2;;
    --distro) only_distro=$2; shift 2;;
    --registry) registry=$2; shift 2;;
    --report-dir) report_dir=$2; shift 2;;
    -h|--help) usage; exit 0;;
    *) usage >&2; exit 2;;
  esac
done
case "$mode" in binary|installer|browser|backend|full|complete) ;; *) usage >&2; exit 2;; esac
[[ -n "$artifact" ]] || artifact=$(find "$repo/release-artifacts" -maxdepth 1 -type f -name 'codexpilot-v*-linux-x86_64.tar.gz' -print -quit 2>/dev/null || true)
if [[ "$mode" == binary || "$mode" == installer || "$mode" == full ]]; then
  [[ -f "$artifact" ]] || { echo 'candidate artifact required' >&2; exit 2; }
fi
[[ -n "$report_dir" ]] || report_dir="$repo/compatibility-results/$(date +%Y%m%d-%H%M%S)"
mkdir -p "$report_dir"
json="$report_dir/results.jsonl"; csv="$report_dir/summary.csv"
markdown="$report_dir/report.md"; junit="$report_dir/junit.xml"
: > "$json"; printf 'scope,distribution,image,result,detail\n' > "$csv"

resolve_image() {
  local image="$registry/$1"
  if docker image inspect "$image" >/dev/null 2>&1 || docker pull "$image" >/dev/null; then
    printf '%s\n' "$image"
  fi
}

binary_matrix() {
  local distribution image key log result detail digest rc
  for distribution in debian:13-slim debian:12-slim debian:11-slim ubuntu:26.04 ubuntu:24.04 ubuntu:22.04 ubuntu:20.04; do
    key=$(dist_key "$distribution")
    [[ -z "$only_distro" || "$key" == "$only_distro" ]] || continue
    image=$(resolve_image "$distribution" || true)
    if [[ -z "$image" ]]; then
      record binary "$key" "" BLOCKED_REGISTRY "image unavailable through $registry"
      continue
    fi
    digest=$(docker image inspect --format '{{index .RepoDigests 0}}' "$image" 2>/dev/null || true)
    log="$report_dir/$key.log"
    set +e
    docker run --rm --network none --cap-drop ALL --security-opt no-new-privileges --user 1000:1000 \
      -v "$(realpath "$artifact"):/input/artifact:ro" "$image" /bin/sh -c '
        set -eu
        cat /etc/os-release
        printf "ARCH=%s\n" "$(uname -m)"
        printf "GLIBC=%s\n" "$(getconf GNU_LIBC_VERSION 2>/dev/null || true)"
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
    if ((rc == 0)) && grep -q '^BINARY_EXECUTION=PASS$' "$log"; then
      result=PASS
    elif grep -Eq 'GLIBC_[0-9.]+.*not found' "$log"; then
      result=FAIL_GLIBC
    elif grep -q 'error while loading shared libraries' "$log"; then
      result=FAIL_SHARED_LIBRARY
    else
      result=FAIL_OTHER
    fi
    detail=$digest
    record binary "$key" "$image" "$result" "$detail"
  done
}

installer_checks() {
  local checksums lifecycle_args
  checksums=$(dirname "$artifact")/SHA256SUMS
  [[ -f "$checksums" ]] || { record installer local local BLOCKED 'SHA256SUMS missing beside artifact'; return; }
  lifecycle_args=("$artifact" "$checksums")
  if [[ -n "${CODEXPILOT_PREVIOUS_ARTIFACT:-}" || -n "${CODEXPILOT_PREVIOUS_CHECKSUMS:-}" ]]; then
    [[ -f "${CODEXPILOT_PREVIOUS_ARTIFACT:-}" && -f "${CODEXPILOT_PREVIOUS_CHECKSUMS:-}" ]] || {
      record installer local local BLOCKED 'previous artifact/checksum pair is incomplete'
      return
    }
    lifecycle_args+=("$CODEXPILOT_PREVIOUS_ARTIFACT" "$CODEXPILOT_PREVIOUS_CHECKSUMS")
  fi
  if "$repo/scripts/test-installer.sh" "$artifact" "$checksums" > "$report_dir/installer.log" 2>&1 &&
     "$repo/scripts/test-installer-lifecycle.sh" "${lifecycle_args[@]}" >> "$report_dir/installer.log" 2>&1; then
    record installer local local PASS 'fresh repeat checksum lifecycle'
  else
    record installer local local FAIL 'see installer.log'
  fi
}

browser_checks() {
  if corepack npm --prefix "$repo/web" run typecheck > "$report_dir/browser.log" 2>&1 &&
     corepack npm --prefix "$repo/web" run build >> "$report_dir/browser.log" 2>&1 &&
     corepack npm --prefix "$repo/web" run test:push >> "$report_dir/browser.log" 2>&1 &&
     corepack npm --prefix "$repo/web" run test:service-worker >> "$report_dir/browser.log" 2>&1 &&
     corepack npm --prefix "$repo/web" run test:responsive >> "$report_dir/browser.log" 2>&1; then
    record browser local local PASS 'typecheck build push service-worker responsive'
  else
    record browser local local FAIL 'see browser.log'
  fi
}

backend_checks() {
  if "$repo/scripts/compatibility/backend-integration.sh" --artifact "$artifact" --report-dir "$report_dir" > "$report_dir/backend.log" 2>&1; then
    record backend isolated isolated PASS 'actual packaged executable'
  else
    record backend isolated isolated NOT_TESTED 'see backend.log'
  fi
}

case "$mode" in
  binary) binary_matrix;;
  installer) installer_checks;;
  browser) browser_checks;;
  backend) backend_checks;;
  full) binary_matrix; installer_checks; browser_checks; backend_checks;;
  complete)
    binary_matrix; installer_checks; browser_checks; backend_checks
    node "$repo/scripts/compatibility/capability-report.mjs" --matrix "$repo/tests/acceptance/capability-matrix.json" --report-dir "$report_dir/capabilities"
    ;;
esac

{
  echo '# CodexPilot compatibility report'
  echo
  echo "- Artifact: $(basename "$artifact")"
  echo "- Mode: $mode"
  echo "- Registry prefix: $registry"
  echo
  echo '| Scope | Distribution | Image | Result | Detail |'
  echo '| --- | --- | --- | --- | --- |'
  tail -n +2 "$csv" | awk -F, '{printf "| %s | %s | %s | %s | %s |\n",$1,$2,$3,$4,$5}'
} > "$markdown"
{
  echo '<?xml version="1.0" encoding="UTF-8"?>'
  echo '<testsuite name="codexpilot-compatibility">'
  while IFS=, read -r scope distribution image result detail; do
    [[ "$scope" == scope ]] && continue
    if [[ "$result" == PASS ]]; then
      echo "  <testcase classname=\"$scope\" name=\"$distribution\"/>"
    else
      echo "  <testcase classname=\"$scope\" name=\"$distribution\"><failure message=\"$result\">$detail</failure></testcase>"
    fi
  done < "$csv"
  echo '</testsuite>'
} > "$junit"
printf 'JSONL: %s\nCSV: %s\nMarkdown: %s\nJUnit: %s\n' "$json" "$csv" "$markdown" "$junit"
