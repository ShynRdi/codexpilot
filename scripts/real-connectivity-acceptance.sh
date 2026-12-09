#!/usr/bin/env bash
set -Eeuo pipefail

# Real connectivity acceptance is deliberately opt-in and host-local. The
# script refuses production configuration, verifies provider identity before
# any lifecycle mutation, and cleans up only resources started here.
config=${CODEXPILOT_CONNECTION_CONFIG:?Set CODEXPILOT_CONNECTION_CONFIG to an isolated connections.json}
requested_provider=${1:?Usage: CODEXPILOT_CONNECTION_CONFIG=/path/connections.json scripts/real-connectivity-acceptance.sh PROVIDER_ID}

[[ "$config" = /* ]] || { echo "configuration path must be absolute" >&2; exit 2; }
[[ -f "$config" ]] || { echo "isolated connection configuration does not exist: $config" >&2; exit 2; }
resolved_config=$(realpath "$config")
home=${HOME:-}
case "$resolved_config" in
  "$home"/.config/codexpilot/*|"$home"/.local/share/codexpilot/*|"$home"/Library/Application\ Support/CodexPilot/*|"$home"/AppData/Roaming/CodexPilot/*)
    echo "refusing production CodexPilot configuration path: $resolved_config" >&2
    exit 2
    ;;
esac

configured_provider=$(python3 - "$resolved_config" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as handle:
    value = json.load(handle)
print(value.get("providerId", value.get("provider", "")))
PY
)
[[ "$configured_provider" == "$requested_provider" ]] || {
  echo "provider mismatch: requested=$requested_provider configured=$configured_provider" >&2
  exit 2
}

started_by_invocation=0
server_pid=
tmp=
cleanup() {
  local status=$?
  if ((started_by_invocation)); then
    CODEXPILOT_CONNECTION_CONFIG="$resolved_config" cargo run --locked -- connect stop >/dev/null 2>&1 || true
  fi
  if [[ -n "$server_pid" ]]; then
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
  fi
  [[ -n "$tmp" ]] && rm -rf "$tmp"
  exit "$status"
}
trap cleanup EXIT INT TERM

if [[ "$requested_provider" == "loopback" ]]; then
  tmp=$(mktemp -d "${TMPDIR:-/tmp}/codexpilot-connectivity.XXXXXX")
  bind=$(python3 - "$resolved_config" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as handle:
    value = json.load(handle)
print(value.get("backendBind", value.get("bind", "127.0.0.1:8787")))
PY
  )
  [[ "$bind" == 127.0.0.1:* ]] || { echo "loopback acceptance requires a loopback bind" >&2; exit 2; }
  port=${bind##*:}
  [[ "$port" =~ ^[0-9]+$ && "$port" != 0 ]] || { echo "loopback acceptance requires an unused non-zero port" >&2; exit 2; }

  workspace="$tmp/workspace"
  mkdir -p "$workspace"
  cargo build --locked --bin acp_fixture_agent >/dev/null
  python3 - "$tmp/agents.json" "$workspace" "$PWD/target/debug/acp_fixture_agent" <<'PY'
import json, sys
path, workspace, executable = sys.argv[1:]
value = {"schemaVersion": 1, "providers": [{
    "providerId": "custom-acp", "instanceId": "rc-loopback-fixture",
    "displayName": "Release candidate ACP fixture", "executable": executable,
    "args": [], "enabled": True, "protocol": "acp",
    "workspaceRoots": [workspace]
}]}
with open(path, "w", encoding="utf-8") as handle:
    json.dump(value, handle)
PY
  auth_config="$tmp/config.json"
  base="http://$bind"
  CODEXPILOT_AGENTS_CONFIG="$tmp/agents.json" \
    CODEXPILOT_CONFIG="$auth_config" \
    cargo run --locked -- serve --bind "$bind" --web-dir web/dist --config "$auth_config" \
    >"$tmp/server.log" 2>&1 &
  server_pid=$!
  for _ in $(seq 1 80); do
    [[ "$(curl -s -o /dev/null -w '%{http_code}' "$base/healthz" || true)" == 200 ]] && break
    sleep 0.1
  done
  test "$(curl -s -o /dev/null -w '%{http_code}' "$base/healthz")" = 200
  test "$(curl -s -o /dev/null -w '%{http_code}' "$base/api/v2/agents")" = 401
  code=$(python3 - "$auth_config" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as handle:
    print(json.load(handle)["pairing"]["code"])
PY
  )
  jar="$tmp/cookies.txt"
  curl -fsS -c "$jar" -H "Origin: $base" -H 'Content-Type: application/json' \
    -d "{\"code\":\"$code\",\"deviceName\":\"release-candidate\"}" \
    "$base/api/auth/pair" >/dev/null
  test "$(curl -s -o /dev/null -w '%{http_code}' -b "$jar" "$base/api/v2/agents")" = 200
  session=$(curl -fsS -b "$jar" -H "Origin: $base" -H 'Content-Type: application/json' \
    -d "{\"instanceId\":\"rc-loopback-fixture\",\"workspace\":\"$workspace\",\"clientRequestId\":\"rc-loopback-create\"}" \
    "$base/api/v2/sessions")
  session_id=$(python3 -c 'import json,sys; print(json.loads(sys.argv[1])["id"])' "$session")
  ws_status=$(curl -s -o /dev/null -w '%{http_code}' --max-time 2 --http1.1 -b "$jar" \
    -H "Origin: $base" -H 'Connection: Upgrade' -H 'Upgrade: websocket' \
    -H 'Sec-WebSocket-Version: 13' -H 'Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==' \
    "$base/api/v2/sessions/$session_id/events" || true)
  test "$ws_status" = 101
  echo "LOOPBACK_ACCEPTANCE=PASS health=200 unauthenticated=401 pairing=200 authenticated_agents=200 websocket=101"
  exit 0
fi

[[ "${CODEXPILOT_REAL_CONNECTIVITY_ALLOW_MUTATION:-}" == yes ]] || {
  echo "external provider mutation requires CODEXPILOT_REAL_CONNECTIVITY_ALLOW_MUTATION=yes" >&2
  echo "status-only checks were intentionally not executed" >&2
  exit 2
}

CODEXPILOT_CONNECTION_CONFIG="$resolved_config" cargo run --locked -- connect status
CODEXPILOT_CONNECTION_CONFIG="$resolved_config" cargo run --locked -- connect doctor
before=$(python3 - "$resolved_config" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as handle:
    value = json.load(handle)
print(json.dumps(value.get("managedResources", []), sort_keys=True))
PY
)
if CODEXPILOT_CONNECTION_CONFIG="$resolved_config" cargo run --locked -- connect start; then
  started_by_invocation=1
else
  after=$(python3 - "$resolved_config" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as handle:
    value = json.load(handle)
print(json.dumps(value.get("managedResources", []), sort_keys=True))
PY
  )
  [[ "$after" == "$before" ]] || started_by_invocation=1
  exit 1
fi
CODEXPILOT_CONNECTION_CONFIG="$resolved_config" cargo run --locked -- connect status
echo "External reachability is not inferred from local status; verify trusted HTTPS and the external network separately."
echo "REAL_CONNECTIVITY_ACCEPTANCE_PROVIDER=$requested_provider STARTED_BY_INVOCATION=$started_by_invocation"
