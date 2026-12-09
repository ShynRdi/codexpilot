#!/usr/bin/env bash
set -Eeuo pipefail

# Safe real-connectivity entry point. It only acts on the host-local
# connections.json selected by the caller. Public providers require explicit
# consent and a verified HTTPS endpoint.
provider=${1:?Usage: CODEXPILOT_CONNECTION_CONFIG=/path/connections.json scripts/real-connectivity-acceptance.sh PROVIDER_ID}

printf 'Selected provider: %s\n' "$provider"
printf '%s\n' '1. Current host-local status:'
cargo run --locked -- connect status
printf '%s\n' '2. Read-only diagnostics:'
cargo run --locked -- connect doctor
printf '%s\n' '3. Start only the explicitly selected configured provider:'
cargo run --locked -- connect start
printf '%s\n' '4. Verify status after startup:'
cargo run --locked -- connect status
printf '%s\n' '5. Stop only the owned resource:'
cargo run --locked -- connect stop
printf 'REAL_CONNECTIVITY_ACCEPTANCE_PROVIDER=%s\n' "$provider"
