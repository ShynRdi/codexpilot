#!/usr/bin/env bash
set -euo pipefail
archive=${1:?archive path required}; checksums=${2:?SHA256SUMS path required}
root=$(mktemp -d); trap 'rm -rf "$root"' EXIT
scripts_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
prefix="$root/opt"; bindir="$root/bin"; service_dir="$root/service"; config="$root/state/config.json"; mkdir -p "$(dirname "$config")"
version_path=$(tar -tzf "$archive" | awk -F/ '$NF == "VERSION" {print; found=1} END {if (!found) exit 1}')
version=$(tar -xOf "$archive" "$version_path")
"$scripts_dir/install.sh" --artifact "$archive" --checksums "$checksums" --prefix "$prefix" --bin-dir "$bindir" --service-dir "$service_dir" --no-service
printf '%s\n' '{"synthetic":"preserve-me"}' > "$config"
# Simulate an older installed layout before the in-place upgrade.
printf '%s\n' '0.9.0' > "$prefix/current/VERSION"
printf '%s\n' 'legacy-marker' > "$prefix/current/legacy-marker"
fail_fake="$root/fail-fake"; mkdir -p "$fail_fake"
cat > "$fail_fake/systemctl" <<'EOF'
#!/usr/bin/env bash
exit 1
EOF
chmod +x "$fail_fake/systemctl"
if PATH="$fail_fake:$PATH" "$scripts_dir/install.sh" --artifact "$archive" --checksums "$checksums" --prefix "$prefix" --bin-dir "$bindir" --service-dir "$service_dir"; then
  echo "failed service activation unexpectedly succeeded" >&2
  exit 1
fi
test "$(cat "$prefix/current/VERSION")" = '0.9.0'
test -f "$prefix/current/legacy-marker"
"$scripts_dir/install.sh" --artifact "$archive" --checksums "$checksums" --prefix "$prefix" --bin-dir "$bindir" --service-dir "$service_dir" --no-service
test "$(cat "$config")" = '{"synthetic":"preserve-me"}'
test "$(cat "$prefix/current/VERSION")" = "$version"
test ! -e "$prefix/current/legacy-marker"
fake="$root/fake"; mkdir -p "$fake"
cat > "$fake/systemctl" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "${CODEXPILOT_FAKE_SYSTEMCTL_LOG:?}"
exit 0
EOF
cat > "$fake/codex" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' 'codex-cli 0.173.0'
EOF
chmod +x "$fake/systemctl" "$fake/codex"
export CODEXPILOT_FAKE_SYSTEMCTL_LOG="$root/systemctl.log"
export CODEXPILOT_CONFIG="$config"
export CODEXPILOT_WEB_DIR="$prefix/current/web/dist"
PATH="$fake:$bindir:$PATH" "$bindir/codexpilot" doctor > "$root/doctor.txt"
PATH="$fake:$bindir:$PATH" "$bindir/codexpilot" start
PATH="$fake:$bindir:$PATH" "$bindir/codexpilot" stop
PATH="$fake:$bindir:$PATH" "$bindir/codexpilot" status
PATH="$fake:$bindir:$PATH" "$bindir/codexpilot" uninstall
grep -q 'start codexpilot.service' "$root/systemctl.log"
grep -q 'stop codexpilot.service' "$root/systemctl.log"
grep -q 'status codexpilot.service' "$root/systemctl.log"
grep -q 'disable --now codexpilot.service' "$root/systemctl.log"
grep -q "codexpilot: $version" "$root/doctor.txt"
if PATH="$fake:$bindir:$PATH" "$bindir/codexpilot" uninstall --purge >/dev/null 2>&1; then
  echo "unsupported purge unexpectedly succeeded" >&2
  exit 1
fi
test -f "$config"
echo "lifecycle, state preservation, management commands and purge safety passed"
