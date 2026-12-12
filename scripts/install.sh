#!/usr/bin/env bash
set -Eeuo pipefail

artifact=""
checksums=""
home_dir=${HOME:-}
prefix=${CODEXPILOT_PREFIX:-${home_dir:+$home_dir/.local/opt/codexpilot}}
bin_dir=${CODEXPILOT_BIN_DIR:-${home_dir:+$home_dir/.local/bin}}
host_os=$(uname -s)
if [[ "$host_os" == Darwin ]]; then
  service_dir=${CODEXPILOT_SERVICE_DIR:-${home_dir:+$home_dir/Library/LaunchAgents}}
else
  service_dir=${CODEXPILOT_SERVICE_DIR:-${home_dir:+$home_dir/.config/systemd/user}}
fi
install_service=1

usage() {
  printf '%s\n' "Usage: install.sh --artifact ARCHIVE --checksums SHA256SUMS [--prefix DIR] [--bin-dir DIR] [--service-dir DIR] [--no-service]"
}
fail() { echo "install: $*" >&2; exit 1; }

while (($#)); do
  case "$1" in
    --artifact) artifact=${2:?missing archive}; shift 2;;
    --checksums) checksums=${2:?missing checksum file}; shift 2;;
    --prefix) prefix=${2:?missing prefix}; shift 2;;
    --bin-dir) bin_dir=${2:?missing bin directory}; shift 2;;
    --service-dir) service_dir=${2:?missing service directory}; shift 2;;
    --no-service) install_service=0; shift;;
    -h|--help) usage; exit 0;;
    *) usage >&2; exit 2;;
  esac
done

[[ -n "$artifact" && -n "$checksums" && -f "$artifact" && -f "$checksums" ]] || { usage >&2; exit 2; }
[[ "$prefix" == /* && "$bin_dir" == /* && "$service_dir" == /* ]] || fail "installation paths must be absolute"
if command -v sha256sum >/dev/null; then
  checksum_command=(sha256sum)
elif command -v shasum >/dev/null; then
  checksum_command=(shasum -a 256)
else
  fail "sha256sum or shasum is required"
fi

if ((install_service)); then
  if [[ "$host_os" == Darwin ]]; then
    command -v launchctl >/dev/null || fail "launchctl is required unless --no-service is used"
    command -v id >/dev/null || fail "id is required unless --no-service is used"
  else
    command -v systemctl >/dev/null || fail "systemctl is required unless --no-service is used"
  fi
  [[ "$host_os" == Darwin ]] || command -v timeout >/dev/null || fail "timeout is required for bounded service activation"
  command -v curl >/dev/null || fail "curl is required for application readiness checks"
  default_prefix="$home_dir/.local/opt/codexpilot"
  if [[ "$host_os" == Darwin ]]; then default_service_dir="$home_dir/Library/LaunchAgents"; else default_service_dir="$home_dir/.config/systemd/user"; fi
  [[ "$prefix" == "$default_prefix" && "$service_dir" == "$default_service_dir" ]] || \
    fail "custom prefix or service directory requires --no-service; install the unit explicitly after review"
  [[ "$prefix" != *[[:space:]]* && "$service_dir" != *[[:space:]]* ]] || fail "service paths containing whitespace are unsupported"
fi

config_env_file="$home_dir/.config/codexpilot/codexpilot.env"
config_value() {
  local key=$1 value
  [[ -f "$config_env_file" ]] || return 1
  value=$(sed -nE "s/^[[:space:]]*${key}=((\"[^\"]*\")|('[^']*')|[^[:space:]#]+).*/\1/p" "$config_env_file" | head -n1)
  [[ -n "$value" ]] || return 1
  case "$value" in
    \"*\") value=${value:1:${#value}-2};;
    \'*\') value=${value:1:${#value}-2};;
  esac
  [[ "$value" != *$'\n'* && "$value" != *$'\r'* ]] || return 1
  printf '%s' "$value"
}

health_timeout=${CODEXPILOT_HEALTH_TIMEOUT:-30}
[[ "$health_timeout" =~ ^[1-9][0-9]*$ && "$health_timeout" -le 120 ]] || fail "CODEXPILOT_HEALTH_TIMEOUT must be an integer from 1 to 120"
health_url=$(config_value CODEXPILOT_HEALTH_URL || true)
configured_bind=$(config_value CODEXPILOT_BIND || true)
configured_bind=${configured_bind:-127.0.0.1:8787}
configured_tls_cert=$(config_value CODEXPILOT_TLS_CERT || true)
configured_tls_key=$(config_value CODEXPILOT_TLS_KEY || true)
health_ca=$(config_value CODEXPILOT_HEALTH_CA || true)

if ((install_service)); then
  if [[ -z "$health_url" ]]; then
    health_scheme=http
    if [[ -n "$configured_tls_cert" || -n "$configured_tls_key" ]]; then
      [[ -n "$configured_tls_cert" && -n "$configured_tls_key" ]] || fail "both CODEXPILOT_TLS_CERT and CODEXPILOT_TLS_KEY are required for HTTPS readiness"
      health_scheme=https
    fi
    if [[ "$configured_bind" =~ ^\[([^]]+)\]:([0-9]+)$ ]]; then
      health_host="[${BASH_REMATCH[1]}]"
      health_port="${BASH_REMATCH[2]}"
      [[ "$health_host" == "[::]" ]] && health_host='[::1]'
    elif [[ "$configured_bind" =~ ^([^:]+):([0-9]+)$ ]]; then
      health_host="${BASH_REMATCH[1]}"
      health_port="${BASH_REMATCH[2]}"
      [[ "$health_host" == "0.0.0.0" ]] && health_host=127.0.0.1
    else
      fail "CODEXPILOT_BIND must be a host:port or [ipv6]:port value"
    fi
    health_url="$health_scheme://$health_host:$health_port/healthz"
  fi
  [[ "$health_url" =~ ^https?:// ]] || fail "CODEXPILOT_HEALTH_URL must use http or https"
  [[ "$health_url" =~ ^https?://(\[[^]]+\]|[^/:]+):[0-9]+/healthz$ ]] || fail "CODEXPILOT_HEALTH_URL must be an explicit host:port /healthz URL"
  health_url_host=${BASH_REMATCH[1]}
  configured_bind_host=""
  if [[ "$configured_bind" =~ ^\[([^]]+)\]:([0-9]+)$ ]]; then
    configured_bind_host="[${BASH_REMATCH[1]}]"
  elif [[ "$configured_bind" =~ ^([^:]+):([0-9]+)$ ]]; then
    configured_bind_host="${BASH_REMATCH[1]}"
  fi
  if [[ "$health_url_host" == "127.0.0.1" || "$health_url_host" == "localhost" || "$health_url_host" == "[::1]" ]]; then
    health_host_allowed=1
  elif [[ "$health_url_host" == "$configured_bind_host" && "$health_url_host" != "0.0.0.0" ]]; then
    health_host_allowed=1
  else
    health_host_allowed=0
  fi
  ((health_host_allowed == 1)) || fail "CODEXPILOT_HEALTH_URL must target the configured local bind address"
  if [[ "$health_url" == https://* && -n "$health_ca" ]]; then
    [[ -f "$health_ca" && -r "$health_ca" ]] || fail "CODEXPILOT_HEALTH_CA is not readable"
  fi
fi

expected=$(awk -v name="$(basename "$artifact")" '$2 == name || $2 == "*" name {print $1; exit}' "$checksums")
[[ "$expected" =~ ^[0-9a-fA-F]{64}$ ]] || fail "no checksum for $(basename "$artifact")"
actual=$("${checksum_command[@]}" "$artifact" | awk '{print $1}')
[[ "$actual" == "$expected" ]] || fail "checksum mismatch; refusing installation"

tmp=$(mktemp -d)
state_tmp=$(mktemp -d)
cleanup() { rm -rf "$tmp" "$state_tmp"; }
trap cleanup EXIT
tar -xzf "$artifact" -C "$tmp"
root=$(find "$tmp" -mindepth 1 -maxdepth 1 -type d -print -quit)
[[ -n "$root" && -x "$root/codexpilot" && -f "$root/web/dist/index.html" ]] || fail "release archive is incomplete"

if [[ "$host_os" == Darwin ]]; then
  case "$(uname -m)" in
    x86_64|amd64) expected_target=macos-x86_64;;
    aarch64|arm64) expected_target=macos-aarch64;;
    *) fail "unsupported host architecture: $(uname -m)";;
  esac
else
  case "$(uname -m)" in
    x86_64|amd64) expected_target=linux-x86_64;;
    aarch64|arm64) expected_target=linux-aarch64;;
    *) fail "unsupported host architecture: $(uname -m)";;
  esac
fi
[[ "$(basename "$root")" == *"-$expected_target" ]] || fail "release target does not match host architecture"
version=$(cat "$root/VERSION" 2>/dev/null || true)
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.-]+)?$ ]] || fail "release VERSION is invalid"
candidate_release_id=$(cat "$root/RELEASE_ID" 2>/dev/null || true)
if [[ -n "$candidate_release_id" ]]; then
  [[ "$candidate_release_id" =~ ^[0-9a-fA-F]{40}$ ]] || fail "release RELEASE_ID is invalid"
else
  candidate_release_id=$version
fi
if ! candidate_version=$("$root/codexpilot" --version 2>&1); then
  echo "candidate binary is incompatible with this host; existing installation was preserved" >&2
  echo "$candidate_version" >&2
  exit 1
fi
grep -Fq "codexpilot $version" <<<"$candidate_version" || fail "binary/VERSION mismatch"
if [[ -f "$root/COMPONENTS.sha256" ]]; then
  (cd "$root" && "${checksum_command[@]}" -c COMPONENTS.sha256 >/dev/null) || fail "release component checksum mismatch"
  [[ "$("$root/codexpilot" release-id)" == "$candidate_release_id" &&
     "$(cat "$root/web/dist/RELEASE_ID")" == "$candidate_release_id" ]] || fail "release source identity mismatch"
fi
if [[ -x "$root/scripts/check-elf-compatibility.sh" ]] && command -v readelf >/dev/null; then
  "$root/scripts/check-elf-compatibility.sh" "$root/codexpilot" "${CODEXPILOT_GLIBC_BASELINE:-2.31}"
fi

current_link="$prefix/current"
binary_link="$bin_dir/codexpilot"
if [[ "$host_os" == Darwin ]]; then service_unit="$service_dir/com.shynrdi.codexpilot.plist"; else service_unit="$service_dir/codexpilot.service"; fi
target="$prefix/releases/$version"
staging="$prefix/releases/.codexpilot-$version.$$"
backup="$prefix/releases/.previous-$version.$$"
previous_current_kind=absent
previous_current_target=""
previous_binary_kind=absent
previous_binary_target=""
previous_version=""
previous_release_id=""
previous_service_exists=0
previous_enabled=""
previous_active=""
target_moved=0
candidate_installed=0
links_mutated=0
service_mutated=0

if [[ -L "$current_link" ]]; then
  previous_current_kind=symlink
  previous_current_target=$(readlink "$current_link")
  previous_version=$(cat "$current_link/VERSION" 2>/dev/null || true)
  previous_release_id=$(cat "$current_link/RELEASE_ID" 2>/dev/null || true)
  previous_release_id=${previous_release_id:-$previous_version}
elif [[ -e "$current_link" ]]; then
  fail "current path exists but is not a symlink; refusing to modify it"
fi
if [[ -L "$binary_link" ]]; then
  previous_binary_kind=symlink
  previous_binary_target=$(readlink "$binary_link")
elif [[ -e "$binary_link" ]]; then
  fail "binary path exists but is not a symlink; refusing to modify it"
fi
if [[ -L "$target" ]]; then
  fail "release target is a symlink; refusing to modify it"
elif [[ -e "$target" && ! -d "$target" ]]; then
  fail "release target exists but is not a directory"
fi
[[ ! -e "$backup" && ! -L "$backup" ]] || fail "stale installer rollback backup exists: $backup"
if ((install_service)); then
  if [[ -f "$service_unit" ]]; then
    previous_service_exists=1
    cp -p "$service_unit" "$state_tmp/previous.service"
  elif [[ -e "$service_unit" ]]; then
    fail "service unit path exists but is not a regular file"
  fi
  if [[ "$host_os" == Darwin ]]; then
    uid=$(id -u)
    label=com.shynrdi.codexpilot
    if launchctl print "gui/$uid/$label" >/dev/null 2>&1; then
      previous_enabled=enabled
      previous_active=active
    else
      previous_enabled=disabled
      previous_active=inactive
    fi
  else
    previous_enabled=$(timeout --foreground "${CODEXPILOT_SYSTEMCTL_TIMEOUT:-20}s" systemctl --user is-enabled codexpilot.service 2>/dev/null || true)
    previous_active=$(timeout --foreground "${CODEXPILOT_SYSTEMCTL_TIMEOUT:-20}s" systemctl --user is-active codexpilot.service 2>/dev/null || true)
  fi
fi

systemctl_user() {
  if [[ "$host_os" != Darwin ]]; then
    timeout --foreground "${CODEXPILOT_SYSTEMCTL_TIMEOUT:-20}s" systemctl --user "$@"
    return
  fi
  local action=${1:-} uid label="com.shynrdi.codexpilot"; uid=$(id -u)
  shift || true
  case "$action" in
    daemon-reload|enable) return 0;;
    start) launchctl bootstrap "gui/$uid" "$service_unit" 2>/dev/null || launchctl kickstart "gui/$uid/$label";;
    stop|disable) launchctl bootout "gui/$uid/$label" 2>/dev/null || true;;
    restart) launchctl bootout "gui/$uid/$label" 2>/dev/null || true; launchctl bootstrap "gui/$uid" "$service_unit";;
    is-active|is-enabled) launchctl print "gui/$uid/$label" >/dev/null 2>&1;;
    show) printf '%s\n' "$current_link/codexpilot";;
    *) fail "unsupported LaunchAgent action: $action";;
  esac
}

json_string_field() {
  local field=$1 file=$2
  sed -nE "s/.*\"${field}\"[[:space:]]*:[[:space:]]*\"([^\"]*)\".*/\1/p" "$file" | head -n1
}

wait_for_health() {
  local expected_version=$1 expected_release_id=$2
  local deadline=$((SECONDS + health_timeout)) response observed_version observed_release_id
  local reason="endpoint unavailable"
  local response_file="$state_tmp/health.json"
  local curl_args=(--silent --show-error --fail --noproxy '*' --max-time 3 --proto '=http,https')
  if [[ "$health_url" == https://* && -n "$health_ca" ]]; then
    curl_args+=(--cacert "$health_ca")
  fi
  while (( SECONDS <= deadline )); do
    rm -f "$response_file"
    if curl "${curl_args[@]}" --output "$response_file" "$health_url" 2>/dev/null; then
      if ! grep -Eq '"ok"[[:space:]]*:[[:space:]]*true' "$response_file"; then
        reason="health endpoint did not report ok"
      else
        observed_version=$(json_string_field applicationVersion "$response_file")
        observed_release_id=$(json_string_field releaseId "$response_file")
        if [[ "$observed_version" != "$expected_version" ]]; then
          reason="health endpoint reported an unexpected application version"
        elif [[ "$observed_release_id" != "$expected_release_id" ]]; then
          reason="health endpoint reported an unexpected release identity"
        else
          return 0
        fi
      fi
    fi
    sleep 1
  done
  echo "install: application readiness failed: $reason" >&2
  return 1
}

restore_link() {
  local path=$1 kind=$2 target_value=$3
  rm -f "$path"
  if [[ "$kind" == symlink ]]; then
    mkdir -p "$(dirname "$path")"
    ln -s "$target_value" "$path"
  fi
}

rollback() {
  local status=$? rollback_failed=0
  trap - ERR
  set +e
  if ((service_mutated)); then
    systemctl_user stop codexpilot.service >/dev/null 2>&1 || true
    if ((previous_service_exists)); then
      cp -p "$state_tmp/previous.service" "$service_unit" || rollback_failed=1
    else
      rm -f "$service_unit" || rollback_failed=1
    fi
    systemctl_user daemon-reload >/dev/null 2>&1 || rollback_failed=1
    if [[ "$previous_enabled" == enabled* || "$previous_enabled" == static || "$previous_enabled" == indirect ]]; then
      systemctl_user enable codexpilot.service >/dev/null 2>&1 || rollback_failed=1
    else
      systemctl_user disable codexpilot.service >/dev/null 2>&1 || true
    fi
  fi
  if ((candidate_installed)); then rm -rf "$target" || rollback_failed=1; fi
  if ((target_moved)); then mv "$backup" "$target" || rollback_failed=1; fi
  if ((links_mutated)); then
    restore_link "$current_link" "$previous_current_kind" "$previous_current_target" || rollback_failed=1
    restore_link "$binary_link" "$previous_binary_kind" "$previous_binary_target" || rollback_failed=1
  fi
  if ((service_mutated)); then
    if [[ "$previous_active" == active ]]; then
      systemctl_user start codexpilot.service >/dev/null 2>&1 || rollback_failed=1
      if ((rollback_failed == 0)) && [[ -n "$previous_version" ]]; then
        wait_for_health "$previous_version" "$previous_release_id" || rollback_failed=1
      fi
    else
      systemctl_user stop codexpilot.service >/dev/null 2>&1 || true
    fi
  fi
  if ((rollback_failed)); then
    echo "install failed; rollback was incomplete; inspect $prefix and $service_unit" >&2
  else
    echo "install failed; previous installation and service state were restored" >&2
  fi
  exit "$status"
}
trap rollback ERR

mkdir -p "$prefix/releases" "$bin_dir"
rm -rf "$staging"
mkdir -p "$staging"
cp -a "$root/." "$staging/"
if [[ -e "$target" ]]; then
  mv "$target" "$backup"
  target_moved=1
fi
mv "$staging" "$target"
candidate_installed=1
links_mutated=1
ln -sfn "$target" "$current_link"
ln -sfn "$current_link/codexpilot" "$binary_link"

if ((install_service)); then
  mkdir -p "$service_dir"
  service_mutated=1
  if [[ "$host_os" == Darwin ]]; then
    cat > "$service_unit" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>com.shynrdi.codexpilot</string>
<key>ProgramArguments</key><array><string>$current_link/codexpilot</string><string>serve</string></array>
<key>WorkingDirectory</key><string>$current_link</string>
<key>RunAtLoad</key><true/><key>KeepAlive</key><true/>
</dict></plist>
EOF
  else
    cp "$target/deploy/codexpilot-release.service" "$service_unit"
  fi
  if [[ -f "$target/RELEASE_ID" ]]; then
    printf 'CODEXPILOT_RELEASE_ID=%s\n' "$candidate_release_id" > "$target/.codexpilot-release.env"
    chmod 600 "$target/.codexpilot-release.env"
  else
    rm -f "$target/.codexpilot-release.env"
  fi
  systemctl_user daemon-reload
  systemctl_user enable codexpilot.service
  if [[ "$previous_active" == active ]]; then
    systemctl_user restart codexpilot.service
  else
    systemctl_user start codexpilot.service
  fi
  systemctl_user is-active --quiet codexpilot.service
  exec_start=$(systemctl_user show --property=ExecStart --value codexpilot.service)
  if [[ "$exec_start" != *"$current_link/codexpilot"* ]]; then
    echo "install: service readiness could not verify the candidate executable" >&2
    false
  fi
  wait_for_health "$version" "$candidate_release_id" || false
fi

trap - ERR
if ((target_moved)); then rm -rf "$backup"; fi
printf 'Installed CodexPilot %s at %s\n' "$version" "$current_link"
