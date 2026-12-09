#!/usr/bin/env bash
set -Eeuo pipefail

# Safe real-agent entry point. Detection and probe never send a model prompt.
config=${CODEXPILOT_AGENTS_CONFIG:?Set CODEXPILOT_AGENTS_CONFIG to an isolated agents.json}
instance=${1:?Usage: CODEXPILOT_AGENTS_CONFIG=/path/agents.json scripts/real-agent-acceptance.sh INSTANCE_ID}

printf '%s\n' '1. Read-only executable detection:'
cargo run --locked -- agents detect
printf '%s\n' '2. Configured instance diagnostics:'
cargo run --locked -- agents doctor "$instance"
printf '%s\n' '3. Version probe + ACP v1 initialize/shutdown (no prompt):'
cargo run --locked -- agents probe "$instance"
printf '%s\n' 'REAL_AGENT_ACCEPTANCE_PROBE=PASS'
