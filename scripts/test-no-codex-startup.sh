#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
binary="${CODEXPILOT_TEST_BINARY:-${repo_root}/target/debug/codexpilot}"
web_dir="${CODEXPILOT_TEST_WEB_DIR:-${repo_root}/web/dist}"
temp_dir="$(mktemp -d)"
port="${CODEXPILOT_TEST_PORT:-18787}"
pid=""

cleanup() {
    if [[ -n "${pid}" ]] && kill -0 "${pid}" 2>/dev/null; then
        kill "${pid}" 2>/dev/null || true
        wait "${pid}" 2>/dev/null || true
    fi
    rm -rf "${temp_dir}"
}
trap cleanup EXIT

test -x "${binary}"
test -f "${web_dir}/index.html"

# A missing endpoint is intentional: serve must not connect, spawn, or restart
# a native Codex daemon merely to bring up the independent HTTP service.
missing_endpoint="${temp_dir}/no-codex.sock"
config_path="${temp_dir}/config.json"
"${binary}" --socket "${missing_endpoint}" serve \
    --bind "127.0.0.1:${port}" \
    --web-dir "${web_dir}" \
    --config "${config_path}" \
    >"${temp_dir}/stdout.log" 2>"${temp_dir}/stderr.log" &
pid=$!

for _ in $(seq 1 50); do
    if curl --silent --show-error --fail "http://127.0.0.1:${port}/healthz" >/dev/null; then
        exit 0
    fi
    if ! kill -0 "${pid}" 2>/dev/null; then
        cat "${temp_dir}/stderr.log" >&2
        exit 1
    fi
    sleep 0.1
done

cat "${temp_dir}/stderr.log" >&2
exit 1
