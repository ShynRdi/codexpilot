#!/usr/bin/env bash
set -euo pipefail

repo_dir="$(CDPATH= cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
workspace="$(mktemp -d -t codexpilot-phase01.XXXXXX)"
chmod 700 "$workspace"
cleanup() {
    rm -rf -- "$workspace"
}
trap cleanup EXIT

cd "$repo_dir"
echo "Running disposable real-host acceptance in a temporary Codex thread."
cargo run --locked --bin phase01_acceptance -- --workspace "$workspace"

cat <<'CHECKLIST'

The automated disposable-client gate passed. If TUI rendering/survival evidence is required,
use this same command while following the single operator gate below:

1. In a separate terminal, open a Codex TUI in a new disposable workspace.
2. Run `cargo run -- sessions` and identify that exact loaded thread ID by cwd and ID.
3. Run `cargo run -- attach REDACTED_THREAD_ID` and send one no-tools harmless prompt.
4. Confirm the original TUI displays the remote result, then confirm a TUI-originated event
   reaches the attached client. Exercise steer and interrupt only with the observed active turn ID.
5. Enter `quit`; confirm the original TUI remains usable. Do not approve any request automatically.

Record only aggregate PASS/FAIL evidence; do not save IDs, paths, prompts, tokens, or raw events.
CHECKLIST
