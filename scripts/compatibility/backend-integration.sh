#!/usr/bin/env bash
set -Eeuo pipefail

repo=$(cd "$(dirname "$0")/../.." && pwd)
artifact=
report_dir="$repo/compatibility-results/backend"
while (($#)); do
  case "$1" in
    --artifact) artifact=$2; shift 2;;
    --report-dir) report_dir=$2; shift 2;;
    *) echo "unsupported argument: $1" >&2; exit 2;;
  esac
done
[[ -f "$artifact" ]] || { echo "candidate artifact required" >&2; exit 2; }
mkdir -p "$report_dir"
tmp=$(mktemp -d)
mock_pid=
app_pid=
cleanup() {
  [[ -n "$app_pid" ]] && kill "$app_pid" 2>/dev/null || true
  [[ -n "$mock_pid" ]] && kill "$mock_pid" 2>/dev/null || true
  wait "$app_pid" 2>/dev/null || true
  wait "$mock_pid" 2>/dev/null || true
  if [[ -f "$app_log" ]]; then
    sed -E 's/(codexpilot_pairing_code=)[0-9a-f]+/\1[redacted]/g' "$app_log" > "$app_log.redacted"
    mv "$app_log.redacted" "$app_log"
  fi
  rm -rf "$tmp"
}
trap cleanup EXIT

tar -xzf "$artifact" -C "$tmp"
root=$(find "$tmp" -mindepth 1 -maxdepth 1 -type d | head -n1)
workspace="$tmp/workspace"; mkdir -p "$workspace"
socket="$tmp/mock.sock"
config="$tmp/config.json"
mock_log="$report_dir/mock-daemon.log"
app_log="$report_dir/backend-service.log"
port=$((18000 + ($$ % 1000)))
base="http://127.0.0.1:$port"
expected_version=$(cat "$root/VERSION")
expected_release_id=$(cat "$root/RELEASE_ID")

cargo build --locked --bin compatibility_mock_daemon >/dev/null
target/debug/compatibility_mock_daemon "$socket" >"$mock_log" 2>&1 &
mock_pid=$!
for _ in $(seq 1 50); do [[ -S "$socket" ]] && break; sleep 0.1; done
[[ -S "$socket" ]] || { echo "mock daemon did not create its socket" >&2; exit 1; }

CODEXPILOT_SOCKET="$socket" CODEXPILOT_RELEASE_ID="$expected_release_id" CODEXPILOT_VAPID_SUBJECT=mailto:compatibility@example.invalid \
  "$root/codexpilot" serve --bind "127.0.0.1:$port" --web-dir "$root/web/dist" --config "$config" \
  >"$app_log" 2>&1 &
app_pid=$!
for _ in $(seq 1 80); do
  [[ "$(curl -s -o /dev/null -w '%{http_code}' "$base/healthz" || true)" == 200 ]] && break
  sleep 0.1
done
health=$(curl -fsS "$base/healthz")
[[ "$health" == *'"ok":true'* ]] || { echo "health did not report ok" >&2; exit 1; }
[[ "$health" == *"\"applicationVersion\":\"$expected_version\""* ]] || { echo "health version identity mismatch" >&2; exit 1; }
[[ "$health" == *"\"releaseId\":\"$expected_release_id\""* ]] || { echo "health release identity mismatch" >&2; exit 1; }

test "$(curl -s -o /dev/null -w '%{http_code}' "$base/api/sessions")" = 401
# The fixture owns this temporary configuration. Read the one-time challenge
# from it instead of requiring a pairing secret to be written to service logs.
code=$(python3 - "$config" <<'PY'
import json
import sys
with open(sys.argv[1], encoding="utf-8") as handle:
    print(json.load(handle)["pairing"]["code"])
PY
)
[[ -n "$code" ]] || { echo "pairing code unavailable" >&2; exit 1; }
jar="$tmp/cookies.txt"
curl -fsS -c "$jar" -H "Origin: $base" -H 'Content-Type: application/json' \
  -d "{\"code\":\"$code\",\"deviceName\":\"compatibility\"}" "$base/api/auth/pair" >/dev/null

test "$(curl -s -o /dev/null -w '%{http_code}' -b "$jar" "$base/api/sessions")" = 200
test "$(curl -s -o /dev/null -w '%{http_code}' -b "$jar" "$base/api/sessions/thread-test")" = 200
test "$(curl -s -o /dev/null -w '%{http_code}' -b "$jar" "$base/api/sessions/thread-test/history")" = 200
test "$(curl -s -o /dev/null -w '%{http_code}' -b "$jar" "$base/api/models")" = 200
test "$(curl -s -o /dev/null -w '%{http_code}' -b "$jar" "$base/api/usage")" = 200
test "$(curl -s -o /dev/null -w '%{http_code}' -b "$jar" "$base/api/productivity/prompts")" = 200
test "$(curl -s -o /dev/null -w '%{http_code}' -b "$jar" "$base/api/productivity/workflows")" = 200

curl -fsS -b "$jar" -H "Origin: $base" -H 'Content-Type: application/json' \
  -d '{"title":"Compatibility prompt","body":"Reply with COMPATIBILITY_OK","description":"fixture"}' \
  "$base/api/productivity/prompts" >/dev/null
test "$(curl -s -o /dev/null -w '%{http_code}' -b "$jar" "$base/api/productivity/prompts")" = 200

curl -fsS -b "$jar" -H "Origin: $base" -H 'Content-Type: application/json' \
  -d '{"text":"Reply exactly COMPATIBILITY_OK without tools"}' \
  "$base/api/sessions/thread-test/turns" >/dev/null

ws_status=$(curl -s -o /dev/null -w '%{http_code}' --http1.1 -b "$jar" \
  --max-time 3 \
  -H "Origin: $base" -H 'Connection: Upgrade' -H 'Upgrade: websocket' \
  -H 'Sec-WebSocket-Version: 13' -H 'Sec-WebSocket-Key: Y29tcGF0aWJpbGl0eQ==' \
  "$base/api/events/thread-test" || true)
test "$ws_status" = 101
cross_status=$(curl -s -o /dev/null -w '%{http_code}' --http1.1 -b "$jar" \
  --max-time 3 \
  -H 'Origin: https://untrusted.invalid' -H 'Connection: Upgrade' -H 'Upgrade: websocket' \
  -H 'Sec-WebSocket-Version: 13' -H 'Sec-WebSocket-Key: Y29tcGF0aWJpbGl0eQ==' \
  "$base/api/events/thread-test" || true)
test "$cross_status" = 403

if curl -s -o /dev/null -w '%{http_code}' -b "$jar" -H "Origin: $base" \
  -X POST "$base/api/sessions/thread-test/resume" | grep -q '^2'; then
  echo "unsupported resume mutation unexpectedly succeeded" >&2
  exit 1
fi

printf 'BACKEND_INTEGRATION=PASS\n'
printf 'health=200 unauthenticated=401 pairing=200 sessions=200 history=200 models=200 usage=200 websocket=101 cross_origin_websocket=403\n'
