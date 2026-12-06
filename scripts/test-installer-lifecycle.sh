#!/usr/bin/env bash
set -euo pipefail

candidate_archive=${1:?candidate archive path required}
candidate_checksums=${2:?candidate SHA256SUMS path required}
previous_archive=${3:-${CODEXPILOT_PREVIOUS_ARTIFACT:-}}
previous_checksums=${4:-${CODEXPILOT_PREVIOUS_CHECKSUMS:-}}
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
scripts_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)

version_from_archive() {
  local archive=$1 version_path
  version_path=$(tar -tzf "$archive" | awk -F/ '$NF == "VERSION" {print; found=1} END {if (!found) exit 1}')
  tar -xOf "$archive" "$version_path"
}

candidate_version=$(version_from_archive "$candidate_archive")
release_id_from_archive() {
  local archive=$1 release_path
  release_path=$(tar -tzf "$archive" | awk -F/ '$NF == "RELEASE_ID" {print; exit}') || true
  if [[ -n "$release_path" ]]; then
    tar -xOf "$archive" "$release_path"
  else
    version_from_archive "$archive"
  fi
}
candidate_release_id=$(release_id_from_archive "$candidate_archive")
previous_version=""
previous_release_id=""
if [[ -n "$previous_archive" || -n "$previous_checksums" ]]; then
  [[ -f "$previous_archive" && -f "$previous_checksums" ]] || { echo "both previous artifact and checksum are required" >&2; exit 2; }
  previous_version=$(version_from_archive "$previous_archive")
  previous_release_id=$(release_id_from_archive "$previous_archive")
fi

fake_bin="$root/fake-bin"
mkdir -p "$fake_bin"
cat > "$fake_bin/systemctl" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >> "${FAKE_SYSTEMCTL_LOG:?}"
action=""
for arg in "$@"; do
  case "$arg" in
    daemon-reload|enable|disable|start|stop|restart|is-active|is-enabled|show) action=$arg; break;;
  esac
done
state_file=${FAKE_SYSTEMCTL_STATE:?}
enabled=$(sed -n '1p' "$state_file")
active=$(sed -n '2p' "$state_file")
write_state() { printf '%s\n%s\n' "$enabled" "$active" > "$state_file"; }
case "$action" in
  daemon-reload) exit 0;;
  is-enabled) [[ "$enabled" == enabled ]] && { echo enabled; exit 0; } || { echo disabled; exit 1; };;
  is-active)
    if [[ "$active" == active ]]; then
      printf '%s\n' "$*" | grep -q -- '--quiet' || echo active
      exit 0
    fi
    exit 3;;
  enable)
    [[ "${FAKE_SYSTEMCTL_FAIL:-}" == enable ]] && exit 1
    enabled=enabled
    if printf '%s\n' "$*" | grep -q -- '--now'; then active=active; fi
    write_state; exit 0;;
  disable)
    enabled=disabled
    if printf '%s\n' "$*" | grep -q -- '--now'; then active=inactive; fi
    write_state; exit 0;;
  start)
    [[ "${FAKE_SYSTEMCTL_FAIL:-}" == start ]] && exit 1
    active=active; write_state; exit 0;;
  stop) active=inactive; write_state; exit 0;;
  restart)
    [[ "${FAKE_SYSTEMCTL_FAIL:-}" == restart ]] && exit 1
    active=active; write_state; exit 0;;
  show)
    if [[ "${FAKE_SYSTEMCTL_BAD_EXECSTART:-0}" == 1 ]]; then echo /wrong/codexpilot; else echo "${FAKE_EXPECTED_EXECSTART:?}"; fi
    exit 0;;
  *) exit 0;;
esac
EOF
chmod +x "$fake_bin/systemctl"
cat > "$fake_bin/curl" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
output=""
for ((i = 1; i <= $#; i++)); do
  if [[ "${!i}" == "--output" ]]; then
    i=$((i + 1))
    output="${!i}"
  fi
done
count_file=${FAKE_CURL_COUNT_FILE:?}
count=$(cat "$count_file" 2>/dev/null || echo 0)
count=$((count + 1))
printf '%s\n' "$count" > "$count_file"
mode=${FAKE_CURL_MODE:-healthy}
version=${FAKE_HEALTH_VERSION:?}
release_id=${FAKE_HEALTH_RELEASE_ID:?}
case "$mode" in
  down) exit 7;;
  delay)
    if ((count <= ${FAKE_CURL_DELAY_CALLS:-1})); then exit 7; fi
    ;;
  false-positive)
    if ((count <= ${FAKE_CURL_FAIL_CALLS:-1})); then exit 7; fi
    version=${FAKE_HEALTH_FALLBACK_VERSION:?}
    release_id=${FAKE_HEALTH_FALLBACK_RELEASE_ID:?}
    ;;
  rollback)
    if ((count <= ${FAKE_CURL_FAIL_CALLS:-1})); then
      version=0.0.0
      release_id=wrong
    else
      version=${FAKE_HEALTH_FALLBACK_VERSION:?}
      release_id=${FAKE_HEALTH_FALLBACK_RELEASE_ID:?}
    fi
    ;;
  wrong-version)
    version=0.0.0
    release_id=wrong
    ;;
  healthy) ;;
  *) exit 2;;
esac
printf '{"ok":true,"service":"codexpilot","applicationVersion":"%s","releaseId":"%s"}\n' "$version" "$release_id" > "$output"
EOF
chmod +x "$fake_bin/curl"

home="$root/home"
prefix="$home/.local/opt/codexpilot"
bindir="$home/.local/bin"
service_dir="$home/.config/systemd/user"
config="$home/.config/codexpilot/config.json"
mkdir -p "$(dirname "$config")"
printf '%s\n' '{"synthetic":"preserve-me"}' > "$config"
export HOME="$home"
export PATH="$fake_bin:$PATH"
export FAKE_SYSTEMCTL_LOG="$root/systemctl.log"
export FAKE_SYSTEMCTL_STATE="$root/systemctl.state"
export FAKE_EXPECTED_EXECSTART="$prefix/current/codexpilot"
export FAKE_CURL_COUNT_FILE="$root/curl.count"
export CODEXPILOT_HEALTH_TIMEOUT=1
export FAKE_CURL_MODE=healthy

set_fake_state() { printf '%s\n%s\n' "$1" "$2" > "$FAKE_SYSTEMCTL_STATE"; }
reset_log() { : > "$FAKE_SYSTEMCTL_LOG"; }
install_candidate() {
  printf '0\n' > "$FAKE_CURL_COUNT_FILE"
  export FAKE_HEALTH_VERSION="$candidate_version"
  export FAKE_HEALTH_RELEASE_ID="$candidate_release_id"
  "$scripts_dir/install.sh" --artifact "$candidate_archive" --checksums "$candidate_checksums"
}
install_previous() {
  printf '0\n' > "$FAKE_CURL_COUNT_FILE"
  export FAKE_CURL_MODE=healthy
  export FAKE_HEALTH_VERSION="$previous_version"
  export FAKE_HEALTH_RELEASE_ID="$previous_release_id"
  "$scripts_dir/install.sh" --artifact "$previous_archive" --checksums "$previous_checksums"
  printf '%s\n' '# previous-unit-marker' >> "$service_dir/codexpilot.service"
}
assert_old_restored() {
  test "$(readlink "$prefix/current")" = "$previous_current_link_target"
  test "$(readlink "$bindir/codexpilot")" = "$previous_binary_link_target"
  "$prefix/current/codexpilot" --version | grep -q "codexpilot $previous_version"
  grep -q 'previous-unit-marker' "$service_dir/codexpilot.service"
  test "$(cat "$config")" = '{"synthetic":"preserve-me"}'
  test "$(sed -n '1p' "$FAKE_SYSTEMCTL_STATE")" = enabled
  test "$(sed -n '2p' "$FAKE_SYSTEMCTL_STATE")" = active
  test -d "$prefix/releases/$previous_version"
  test ! -e "$prefix/releases/$candidate_version"
}

if [[ -z "$previous_version" ]]; then
  echo "cross-version checks: SKIPPED (provide a published previous-release artifact and checksum as arguments 3 and 4)" >&2
else
  # Fresh candidate failure: no current link, release directory or unit may remain.
  fresh="$root/fresh"
  mkdir -p "$fresh/home"
  set_fake_state disabled inactive
  export HOME="$fresh/home"
  export FAKE_SYSTEMCTL_STATE="$root/fresh.state"
  export FAKE_EXPECTED_EXECSTART="$fresh/home/.local/opt/codexpilot/current/codexpilot"
  printf '%s\n%s\n' disabled inactive > "$FAKE_SYSTEMCTL_STATE"
  export FAKE_SYSTEMCTL_FAIL=start
  if "$scripts_dir/install.sh" --artifact "$candidate_archive" --checksums "$candidate_checksums"; then
    echo "fresh service activation failure was accepted" >&2; exit 1
  fi
  test ! -e "$fresh/home/.local/opt/codexpilot/current"
  test ! -e "$fresh/home/.config/systemd/user/codexpilot.service"
  unset FAKE_SYSTEMCTL_FAIL

  # Install the real published previous-release artifact into the isolated default layout.
  export HOME="$home"
  export FAKE_SYSTEMCTL_STATE="$root/systemctl.state"
  export FAKE_EXPECTED_EXECSTART="$prefix/current/codexpilot"
  set_fake_state disabled inactive
  export FAKE_HEALTH_VERSION="$previous_version"
  export FAKE_HEALTH_RELEASE_ID="$previous_release_id"
  printf '0\n' > "$FAKE_CURL_COUNT_FILE"
  "$scripts_dir/install.sh" --artifact "$previous_archive" --checksums "$previous_checksums"
  test "$(cat "$prefix/current/VERSION")" = "$previous_version"
  test "$(sed -n '2p' "$FAKE_SYSTEMCTL_STATE")" = active
  previous_current_link_target=$(readlink "$prefix/current")
  previous_binary_link_target=$(readlink "$bindir/codexpilot")
  printf '%s\n' '# previous-unit-marker' >> "$service_dir/codexpilot.service"
  previous_unit_hash=$(sha256sum "$service_dir/codexpilot.service" | awk '{print $1}')

  # Cross-version activation failure restores the old target, links, unit and active state.
  reset_log
  export FAKE_CURL_MODE=rollback
  export FAKE_CURL_FAIL_CALLS=0
  export FAKE_HEALTH_FALLBACK_VERSION="$previous_version"
  export FAKE_HEALTH_FALLBACK_RELEASE_ID="$previous_release_id"
  export FAKE_SYSTEMCTL_FAIL=restart
  if install_candidate; then
    echo "cross-version activation failure was accepted" >&2; exit 1
  fi
  unset FAKE_SYSTEMCTL_FAIL
  assert_old_restored
  test "$(sha256sum "$service_dir/codexpilot.service" | awk '{print $1}')" = "$previous_unit_hash"

  # A running service can restart but fails readiness when it does not expose the candidate ExecStart.
  reset_log
  export FAKE_SYSTEMCTL_BAD_EXECSTART=1
  if install_candidate; then
    echo "readiness failure was accepted" >&2; exit 1
  fi
  unset FAKE_SYSTEMCTL_BAD_EXECSTART
  unset FAKE_CURL_MODE FAKE_CURL_FAIL_CALLS FAKE_HEALTH_FALLBACK_VERSION FAKE_HEALTH_FALLBACK_RELEASE_ID
  assert_old_restored

  # A false-positive active state without a responding health endpoint must roll back.
  install_previous
  export FAKE_CURL_MODE=false-positive
  export FAKE_CURL_FAIL_CALLS=2
  export FAKE_HEALTH_FALLBACK_VERSION="$previous_version"
  export FAKE_HEALTH_FALLBACK_RELEASE_ID="$previous_release_id"
  if install_candidate; then
    echo "false-positive active state was accepted" >&2; exit 1
  fi
  unset FAKE_CURL_MODE FAKE_CURL_FAIL_CALLS
  assert_old_restored

  # An incorrect running version must not be accepted as the candidate.
  install_previous
  export FAKE_CURL_MODE=rollback
  export FAKE_CURL_FAIL_CALLS=2
  export FAKE_HEALTH_FALLBACK_VERSION="$previous_version"
  export FAKE_HEALTH_FALLBACK_RELEASE_ID="$previous_release_id"
  if install_candidate; then
    echo "incorrect running version was accepted" >&2; exit 1
  fi
  unset FAKE_CURL_MODE FAKE_CURL_FAIL_CALLS FAKE_HEALTH_FALLBACK_VERSION FAKE_HEALTH_FALLBACK_RELEASE_ID
  assert_old_restored

  # Delayed application readiness is accepted only after the expected identity appears.
  install_previous
  export FAKE_CURL_MODE=delay
  export FAKE_CURL_DELAY_CALLS=1
  install_candidate
  unset FAKE_CURL_MODE FAKE_CURL_DELAY_CALLS
  test "$(cat "$prefix/current/VERSION")" = "$candidate_version"

  # Successful upgrade from the actual previous-release package to the candidate explicitly restarts the active service.
  install_previous
  reset_log
  install_candidate
  test "$(cat "$prefix/current/VERSION")" = "$candidate_version"
  test -d "$prefix/releases/$previous_version"
  test "$(sed -n '2p' "$FAKE_SYSTEMCTL_STATE")" = active
  grep -q -- '--user restart codexpilot.service' "$FAKE_SYSTEMCTL_LOG"
  test "$(cat "$config")" = '{"synthetic":"preserve-me"}'

  # Same-version reinstall failure restores the existing candidate release without losing it.
  reset_log
  export FAKE_SYSTEMCTL_FAIL=restart
  if install_candidate; then
    echo "same-version activation failure was accepted" >&2; exit 1
  fi
  unset FAKE_SYSTEMCTL_FAIL
  test "$(cat "$prefix/current/VERSION")" = "$candidate_version"
  test -d "$prefix/releases/$candidate_version"
  test -f "$prefix/current/codexpilot"
  test "$(sed -n '2p' "$FAKE_SYSTEMCTL_STATE")" = active

  # Custom paths are supported for no-service installs and rejected before state mutation otherwise.
  custom_prefix="$root/custom-prefix"
  custom_bin="$root/custom-bin"
  custom_service="$root/custom-service"
  "$scripts_dir/install.sh" --artifact "$candidate_archive" --checksums "$candidate_checksums" \
    --prefix "$custom_prefix" --bin-dir "$custom_bin" --service-dir "$custom_service" --no-service
  test -x "$custom_bin/codexpilot"
  test ! -e "$custom_service/codexpilot.service"
  rejected_prefix="$root/rejected-prefix"
  if "$scripts_dir/install.sh" --artifact "$candidate_archive" --checksums "$candidate_checksums" \
      --prefix "$rejected_prefix" --bin-dir "$root/rejected-bin" --service-dir "$root/rejected-service"; then
    echo "custom service path was not rejected" >&2; exit 1
  fi
  test ! -e "$rejected_prefix"
  echo "cross-version rollback, readiness, active-service restart, no-service and path-safety checks passed"
fi
