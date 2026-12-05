#!/usr/bin/env bash
set -Eeuo pipefail

artifact=""
checksums=""
home_dir=${HOME:-}
prefix=${CODEXPILOT_PREFIX:-${home_dir:+$home_dir/.local/opt/codexpilot}}
bin_dir=${CODEXPILOT_BIN_DIR:-${home_dir:+$home_dir/.local/bin}}
service_dir=${CODEXPILOT_SERVICE_DIR:-${home_dir:+$home_dir/.config/systemd/user}}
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
command -v sha256sum >/dev/null || fail "sha256sum is required"

if ((install_service)); then
  command -v systemctl >/dev/null || fail "systemctl is required unless --no-service is used"
  command -v timeout >/dev/null || fail "timeout is required for bounded service activation"
  default_prefix="$home_dir/.local/opt/codexpilot"
  default_service_dir="$home_dir/.config/systemd/user"
  [[ "$prefix" == "$default_prefix" && "$service_dir" == "$default_service_dir" ]] || \
    fail "custom prefix or service directory requires --no-service; install the unit explicitly after review"
  [[ "$prefix" != *[[:space:]]* && "$service_dir" != *[[:space:]]* ]] || fail "service paths containing whitespace are unsupported"
fi

expected=$(awk -v name="$(basename "$artifact")" '$2 == name || $2 == "*" name {print $1; exit}' "$checksums")
[[ "$expected" =~ ^[0-9a-fA-F]{64}$ ]] || fail "no checksum for $(basename "$artifact")"
actual=$(sha256sum "$artifact" | awk '{print $1}')
[[ "$actual" == "$expected" ]] || fail "checksum mismatch; refusing installation"

tmp=$(mktemp -d)
state_tmp=$(mktemp -d)
cleanup() { rm -rf "$tmp" "$state_tmp"; }
trap cleanup EXIT
tar -xzf "$artifact" -C "$tmp"
root=$(find "$tmp" -mindepth 1 -maxdepth 1 -type d -print -quit)
[[ -n "$root" && -x "$root/codexpilot" && -f "$root/web/dist/index.html" ]] || fail "release archive is incomplete"

case "$(uname -m)" in
  x86_64|amd64) expected_target=linux-x86_64;;
  aarch64|arm64) expected_target=linux-aarch64;;
  *) fail "unsupported host architecture: $(uname -m)";;
esac
[[ "$(basename "$root")" == *"-$expected_target" ]] || fail "release target does not match host architecture"
version=$(cat "$root/VERSION" 2>/dev/null || true)
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.-]+)?$ ]] || fail "release VERSION is invalid"
if ! candidate_version=$("$root/codexpilot" --version 2>&1); then
  echo "candidate binary is incompatible with this host; existing installation was preserved" >&2
  echo "$candidate_version" >&2
  exit 1
fi
grep -Fq "codexpilot $version" <<<"$candidate_version" || fail "binary/VERSION mismatch"
if [[ -x "$root/scripts/check-elf-compatibility.sh" ]] && command -v readelf >/dev/null; then
  "$root/scripts/check-elf-compatibility.sh" "$root/codexpilot" "${CODEXPILOT_GLIBC_BASELINE:-2.31}"
fi

current_link="$prefix/current"
binary_link="$bin_dir/codexpilot"
service_unit="$service_dir/codexpilot.service"
target="$prefix/releases/$version"
staging="$prefix/releases/.codexpilot-$version.$$"
backup="$prefix/releases/.previous-$version.$$"
previous_current_kind=absent
previous_current_target=""
previous_binary_kind=absent
previous_binary_target=""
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
  previous_enabled=$(timeout --foreground "${CODEXPILOT_SYSTEMCTL_TIMEOUT:-20}s" systemctl --user is-enabled codexpilot.service 2>/dev/null || true)
  previous_active=$(timeout --foreground "${CODEXPILOT_SYSTEMCTL_TIMEOUT:-20}s" systemctl --user is-active codexpilot.service 2>/dev/null || true)
fi

systemctl_user() {
  timeout --foreground "${CODEXPILOT_SYSTEMCTL_TIMEOUT:-20}s" systemctl --user "$@"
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
  cp "$target/deploy/codexpilot-release.service" "$service_unit"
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
fi

trap - ERR
if ((target_moved)); then rm -rf "$backup"; fi
printf 'Installed CodexPilot %s at %s\n' "$version" "$current_link"
