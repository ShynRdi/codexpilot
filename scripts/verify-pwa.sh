#!/usr/bin/env bash
set -euo pipefail

base_url=${CODEXPILOT_BASE_URL:-http://127.0.0.1:8787}
pairing_code=${CODEXPILOT_PAIRING_CODE:-}
cookie_file=$(mktemp)
workspace=$(mktemp -d "${TMPDIR:-/tmp}/codexpilot-pwa-test.XXXXXX")
cleanup() {
  rm -f "$cookie_file"
  rmdir "$workspace" 2>/dev/null || true
}
trap cleanup EXIT
chmod 700 "$workspace"

curl_args=(--fail --silent --show-error --header 'Content-Type: application/json' --cookie "$cookie_file" --cookie-jar "$cookie_file")
health=$(curl "${curl_args[@]}" "$base_url/healthz")
test "$(jq -r .ok <<<"$health")" = true
state=$(curl "${curl_args[@]}" "$base_url/api/auth/state")
if [ "$(jq -r .paired <<<"$state")" = false ]; then
  test -n "$pairing_code"
  curl "${curl_args[@]}" -X POST "$base_url/api/auth/pair" -d "$(jq -nc --arg code "$pairing_code" '{code:$code}')" >/dev/null
fi

sessions=$(curl "${curl_args[@]}" "$base_url/api/sessions")
printf 'HEALTH=PASS\nAUTHENTICATED_API=PASS\nDISCOVERY_WORKSPACES=%s\nDISCOVERY_SESSIONS=%s\n' \
  "$(jq '.workspaces | length' <<<"$sessions")" \
  "$(jq '[.workspaces[] | length] | add // 0' <<<"$sessions")"

ws_thread=$(jq -r '.workspaces | to_entries | .[0].value[0].thread.id // "unknown"' <<<"$sessions")
ws_url="$base_url"
ws_headers=$(mktemp)
ws_exit=0
ws_key=$(printf '%s' 'CodexPilotWSKey!' | base64 -w0)
timeout 3 curl --silent --show-error --cookie "$cookie_file" -D "$ws_headers" -o /dev/null \
  -H 'Connection: Upgrade' -H 'Upgrade: websocket' -H 'Sec-WebSocket-Version: 13' \
  -H "Sec-WebSocket-Key: $ws_key" \
  "$ws_url/api/events/$ws_thread" || ws_exit=$?
grep -q '^HTTP/.* 101 ' "$ws_headers"
rm -f "$ws_headers"
test "$ws_exit" = 0 -o "$ws_exit" = 124
printf 'AUTHENTICATED_WEBSOCKET=PASS\n'

if [ "${CODEXPILOT_PWA_TASK_TEST:-0}" = 1 ]; then
  created=$(curl "${curl_args[@]}" -X POST "$base_url/api/sessions" -d "$(jq -nc --arg cwd "$workspace" '{cwd:$cwd}')")
  thread=$(jq -r .id <<<"$created")
  test -n "$thread" -a "$thread" != null
  curl "${curl_args[@]}" -X POST "$base_url/api/sessions/$thread/turns" \
    -d '{"text":"Reply with exactly PILOT_PWA_OK and nothing else."}' >/dev/null
  completed=0
  for _ in $(seq 1 60); do
    status=$(curl "${curl_args[@]}" "$base_url/api/sessions/$thread")
    if [ "$(jq -r '.status.type // empty' <<<"$status")" = idle ]; then completed=1; break; fi
    sleep 1
  done
  test "$completed" = 1
  history=$(curl "${curl_args[@]}" "$base_url/api/sessions/$thread/history")
  test "$(jq 'length' <<<"$history")" -gt 0
  curl "${curl_args[@]}" -X POST "$base_url/api/sessions/$thread/archive" >/dev/null
  printf 'DISPOSABLE_TASK_AND_HISTORY=PASS\nDISPOSABLE_THREAD_CLEANUP=PASS\n'
  curl "${curl_args[@]}" -X POST "$base_url/api/auth/revoke" >/dev/null
  revoked_state=$(curl "${curl_args[@]}" "$base_url/api/auth/state")
  test "$(jq -r .paired <<<"$revoked_state")" = false
  printf 'DEVICE_REVOCATION=PASS\n'
fi
