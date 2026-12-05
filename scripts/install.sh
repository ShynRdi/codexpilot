#!/usr/bin/env bash
set -euo pipefail
artifact=""; checksums=""; prefix="${CODEXPILOT_PREFIX:-$HOME/.local/opt/codexpilot}"; bin_dir="${CODEXPILOT_BIN_DIR:-$HOME/.local/bin}"; service_dir="${CODEXPILOT_SERVICE_DIR:-$HOME/.config/systemd/user}"; install_service=1
usage() { printf '%s\n' "Usage: install.sh --artifact ARCHIVE --checksums SHA256SUMS [--prefix DIR] [--bin-dir DIR] [--no-service]"; }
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
command -v sha256sum >/dev/null || { echo "sha256sum is required" >&2; exit 1; }
expected=$(awk -v name="$(basename "$artifact")" '$2 == name || $2 == "*" name {print $1; exit}' "$checksums")
[[ "$expected" =~ ^[0-9a-fA-F]{64}$ ]] || { echo "no checksum for $(basename "$artifact")" >&2; exit 1; }
actual=$(sha256sum "$artifact" | awk '{print $1}')
[[ "$actual" == "$expected" ]] || { echo "checksum mismatch; refusing installation" >&2; exit 1; }
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
tar -xzf "$artifact" -C "$tmp"
root=$(find "$tmp" -mindepth 1 -maxdepth 1 -type d | head -n1)
[[ -n "$root" && -x "$root/codexpilot" && -f "$root/web/dist/index.html" ]] || { echo "release archive is incomplete" >&2; exit 1; }
case "$(uname -m)" in
  x86_64|amd64) expected_target=linux-x86_64;;
  aarch64|arm64) expected_target=linux-aarch64;;
  *) echo "unsupported host architecture: $(uname -m)" >&2; exit 1;;
esac
[[ "$(basename "$root")" == *"-$expected_target" ]] || { echo "release target does not match host architecture" >&2; exit 1; }
version=$(cat "$root/VERSION" 2>/dev/null || true)
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.-]+)?$ ]] || { echo "release VERSION is invalid" >&2; exit 1; }
if ! candidate_version=$("$root/codexpilot" --version 2>&1); then
  echo "candidate binary is incompatible with this host; existing installation was preserved" >&2
  echo "$candidate_version" >&2
  exit 1
fi
grep -Fq "codexpilot $version" <<<"$candidate_version" || { echo "binary/VERSION mismatch" >&2; exit 1; }
if [[ -x "$root/scripts/check-elf-compatibility.sh" ]] && command -v readelf >/dev/null; then
  "$root/scripts/check-elf-compatibility.sh" "$root/codexpilot" "${CODEXPILOT_GLIBC_BASELINE:-2.31}"
fi
if ((install_service)) && ! command -v systemctl >/dev/null; then
  echo "systemctl is required unless --no-service is used; existing installation was preserved" >&2
  exit 1
fi
mkdir -p "$prefix/releases" "$bin_dir"
target="$prefix/releases/$version"
staging="$prefix/releases/.codexpilot-$version.$$"
backup=""
rollback() {
  if [[ -n "$backup" && -e "$backup" ]]; then
    rm -rf "$target"
    mv "$backup" "$target"
    ln -sfn "$target" "$prefix/current"
    ln -sfn "$prefix/current/codexpilot" "$bin_dir/codexpilot"
  fi
  rm -rf "$staging"
}
trap rollback ERR
rm -rf "$staging"
mkdir -p "$staging"
cp -a "$root/." "$staging/"
if [[ -e "$target" || -L "$target" ]]; then
  backup="$target.previous.$$"
  mv "$target" "$backup"
fi
mv "$staging" "$target"
ln -sfn "$target" "$prefix/current"
ln -sfn "$prefix/current/codexpilot" "$bin_dir/codexpilot"
if ((install_service)); then
  mkdir -p "$service_dir"; cp "$target/deploy/codexpilot-release.service" "$service_dir/codexpilot.service"; systemctl --user daemon-reload; systemctl --user enable --now codexpilot.service
fi
trap - ERR
if [[ -n "$backup" ]]; then rm -rf "$backup"; fi
printf 'Installed CodexPilot %s at %s\n' "$version" "$prefix/current"
