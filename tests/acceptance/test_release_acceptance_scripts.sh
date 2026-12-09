#!/usr/bin/env bash
set -Eeuo pipefail

repo=$(cd "$(dirname "$0")/../.." && pwd)
connectivity="$repo/scripts/real-connectivity-acceptance.sh"
harness="$repo/scripts/release-candidate-acceptance.sh"
root=$(mktemp -d "${TMPDIR:-/tmp}/codexpilot-acceptance-script-test.XXXXXX")
trap 'rm -rf "$root"' EXIT

write_config() {
  python3 - "$1" "$2" <<'PY'
import json, sys
path, provider = sys.argv[1:]
value = {
    "schemaVersion": 1,
    "providerId": provider,
    "backendBind": "127.0.0.1:18787",
    "externalEndpoint": None,
    "exposureMode": "private",
    "resourceId": "fixture-owned",
    "providerVersion": None,
    "managedResources": [],
    "configurationFingerprint": None,
    "verificationState": "configured",
    "lastVerifiedAt": None,
}
with open(path, "w", encoding="utf-8") as handle:
    json.dump(value, handle)
PY
}

if CODEXPILOT_CONNECTION_CONFIG="$root/missing.json" "$connectivity" loopback >/dev/null 2>&1; then
  echo "missing configuration was accepted" >&2
  exit 1
fi

write_config "$root/mismatch.json" cloudflare-named-tunnel
if CODEXPILOT_CONNECTION_CONFIG="$root/mismatch.json" "$connectivity" loopback >/dev/null 2>&1; then
  echo "provider mismatch was accepted" >&2
  exit 1
fi

fake_bin="$root/bin"
mkdir -p "$fake_bin"
cat > "$fake_bin/cargo" <<'SH'
#!/usr/bin/env bash
set -Eeuo pipefail
printf '%s\n' "$*" >> "$FAKE_CARGO_LOG"
if [[ "$*" == *"connect start"* ]]; then
  python3 - "$FAKE_CONFIG" <<'PY'
import json, sys
path = sys.argv[1]
with open(path, encoding="utf-8") as handle:
    value = json.load(handle)
value["managedResources"] = [{"resourceId": "fixture-owned", "kind": "owned-process", "owner": {"ownerToken": "fixture"}}]
with open(path, "w", encoding="utf-8") as handle:
    json.dump(value, handle)
PY
  exit 1
fi
exit 0
SH
chmod +x "$fake_bin/cargo"

write_config "$root/start-failure.json" cloudflare-named-tunnel
: > "$root/cargo.log"
if PATH="$fake_bin:$PATH" FAKE_CARGO_LOG="$root/cargo.log" FAKE_CONFIG="$root/start-failure.json" \
  CODEXPILOT_REAL_CONNECTIVITY_ALLOW_MUTATION=yes \
  CODEXPILOT_CONNECTION_CONFIG="$root/start-failure.json" "$connectivity" cloudflare-named-tunnel >/dev/null 2>&1; then
  echo "failed provider startup was accepted" >&2
  exit 1
fi
grep -q 'connect stop' "$root/cargo.log" || {
  echo "owned resource was not cleaned after failed startup" >&2
  exit 1
}

report="$root/harness"
if CODEXPILOT_ACCEPTANCE_SELF_TEST=fail CODEXPILOT_ACCEPTANCE_REPORT_DIR="$report" "$harness" >/dev/null 2>&1; then
  echo "failed acceptance gate returned success" >&2
  exit 1
fi
grep -q '| `intentional_failure` | FAIL |' "$report/summary.md" || {
  echo "failed acceptance gate was not recorded in summary" >&2
  exit 1
}

echo "release acceptance script regressions: missing-config, provider-mismatch, failed-start-cleanup, failed-gate-reporting PASS"
