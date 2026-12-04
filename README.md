# CodexPilot

CodexPilot is a self-hosted, single-user mobile PWA for the existing Codex CLI app-server daemon. It uses the Rust core and documented Unix-socket WebSocket protocol; it never starts a second agent, scrapes a terminal, or exposes the raw daemon.

Phase 0 and Phase 1 are complete. Phase 2/direct-access Phase 3 remain operational on the deployed branch. Phase 4B adds explicit exact-thread resume, same-connection native approval responses, validated image input, a workspace-safe file surface and read-only Git changes inspection; daemon-wide ownership is still intentionally not assumed. Phase 4I is the final quality-gate branch and does not publish or tag the repository.

The Phase 4 native capability slice is version-matched to the installed Codex 0.173.0 app-server. The authenticated PWA exposes a searchable native command palette, model/reasoning discovery, future-turn plan/model settings, usage/status, compaction, goals, rename, fork, review, read-only skills/MCP metadata, a centralized approval inbox, Quick Find, per-session drafts and a conservative manual task queue. Phase 4F adds a metadata-only local SQLite telemetry store and Usage Center. Phase 4G and 4G.1 add a separate local productivity store with Prompt Library, manual durable workflows and exact-thread checkpoints, read-only GitHub pull request/CI metadata, pinned sessions, exact Quick Find navigation and a version-matched read-only Agent Monitor. See the [Phase 4G.1 report](docs/PHASE_04G1_REPORT.md).

## Run the application

Keep the existing Codex daemon and TUI running. Build the frontend and release binary, then start the one service:

```sh
corepack npm --prefix web install
corepack npm --prefix web run build
cargo build --locked --release
./target/release/codexpilot serve
```

The safe default is `http://127.0.0.1:8787`. On first start, the service prints a one-time pairing code. Open the URL locally, enter that code, and the authenticated device cookie is stored in the service's mode-0600 configuration file. A later pairing requires explicit device revocation.

For a deliberately configured private interface, use an environment override rather than changing the binary default:

```sh
CODEXPILOT_BIND=192.0.2.10:8787 ./target/release/codexpilot serve
```

Replace the example address only after verifying which workstation interface is reachable from the iPhone VPN. Do not expose all interfaces casually. Direct HTTPS is available with `CODEXPILOT_TLS_CERT` and `CODEXPILOT_TLS_KEY`; an existing trusted reverse proxy can terminate HTTPS in front of the loopback service. Plain HTTP or an untrusted certificate is not a complete iPhone PWA acceptance.

The user service template is `deploy/codexpilot.service`. After a release build and frontend build, `scripts/install-user-service.sh` links and enables it with systemd user scope. The optional `~/.config/codexpilot/codexpilot.env` file can set `CODEXPILOT_BIND`, `CODEXPILOT_CONFIG`, `CODEXPILOT_WEB_DIR`, `CODEXPILOT_TLS_CERT`, and `CODEXPILOT_TLS_KEY` without changing the repository.

### Private HTTPS

For direct iPhone access, keep CodexPilot on loopback and run Caddy as the user-level reverse proxy. The tracked templates are `deploy/Caddyfile.example`, `deploy/codexpilot-caddy.service`, and `deploy/codexpilot-caddy.env.example`. Set the private listener address in the untracked `~/.config/codexpilot/caddy.env`, set `CODEXPILOT_SECURE_COOKIES=true` in the CodexPilot environment file, and enable `codexpilot-caddy.service`. Caddy's `tls internal` certificate is private-CA TLS: export only its public root certificate and verify its fingerprint before trusting it on an iPhone. Caddy binds only the configured interface and proxies WebSockets to `127.0.0.1:8787`.

The private root certificate and Caddy storage stay outside Git. Never copy or expose the CA private key, server key, pairing code, or device token. Alternative relay, cloud, tunnel, and Tailscale transports remain deferred.

## Features and safety

The UI discovers loaded and stored sessions, groups exact working directories, keeps same-directory sessions distinct, reads history, streams native events, submits tasks, steers and interrupts only the exact observed active turn, and shows tool activity and markdown/code output where the protocol exposes it. Stored sessions remain read-only until an explicit exact-thread resume. Command/file approval cards can answer only requests owned by the current authenticated Pilot connection; permission requests and other-client requests remain display-only. Pilot never auto-approves or retries an uncertain mutation.

Pairing protects API and WebSocket routes, state-changing browser requests enforce same-origin checks, authentication is rate-limited, responses are non-cacheable, and service-worker caching is restricted to static shell assets. The service binds loopback by default and does not alter firewall, VPN, daemon, sandbox, or approval configuration.

### Usage and observability

Open **Usage** from the primary navigation to see native rate-limit windows and reset times, native account history summaries, locally observed per-turn token totals, daily/model/workspace breakdowns, context information reported by the native thread, and read-only workstation health. Native account data and local observations are intentionally separate. The telemetry database is created beside the configured service state, uses mode `0600`, and stores only derived metadata; prompts, responses, credentials, uploaded files and raw tool output are excluded. Local usage keeps one coherent native snapshot per exact account/thread/turn identity, marks counter regressions incomplete, and never treats missing telemetry as zero. Collection remains partial when the daemon does not emit a supported event; native historical totals are never backfilled into the local ledger.

Productivity content is stored separately in `productivity.sqlite3`, also mode `0600`, with transactional migrations. Prompt bodies are never submitted automatically; `{{variable}}` values are explicitly requested before insertion into the composer. Workflow execution is manual-only, exact-thread bound, durable and stops at operator checkpoints, errors, disconnects or uncertain native outcomes; it never claims exactly-once execution across an uncertain native boundary. GitHub Center derives the repository from the verified workspace remote and uses fixed read-only Git and `/usr/bin/gh` commands with bounded output and no credentials exposed. Quick Find navigates exact session, prompt and workflow identities without persistently indexing private transcripts. Codex 0.173.0 exposes agent metadata/event shapes but not verified control ownership, so Agent Monitor is read-only and never invents relationships or metrics.

Phase 4H adds independently revocable device records while preserving the existing paired cookie through a versioned migration. New device tokens are stored only as SHA-256 verifiers in a mode-0600 configuration, and a one-time restrictive backup is created during migration. Device Manager supports additional pairing, naming, individual revocation, revoke-other and explicit revoke-all operations; live event WebSockets close after their device is revoked. Hosts are a browser-local directory of direct HTTPS origins with independent authentication—CodexPilot does not proxy hosts or copy credentials. Web Push now uses persistent VAPID keys, RFC-compatible encryption, strict push-service endpoint validation and generic server-side native event delivery. The operator must explicitly set `CODEXPILOT_VAPID_SUBJECT`; physical background/closed-PWA and native-event delivery remain evidence gates. See the [Phase 4H report](docs/PHASE_04H_REPORT.md), [Phase 4I report](docs/PHASE_04I_REPORT.md), [notification guide](docs/NOTIFICATIONS.md) and [connection guide](docs/CONNECTION.md).

## CLI and verification

```sh
cargo run -- probe
cargo run -- sessions
cargo run -- status THREAD_ID
cargo run -- history THREAD_ID
cargo run -- attach THREAD_ID
cargo run -- new --cwd /absolute/path/to/disposable/workspace
scripts/verify-phase01.sh
scripts/verify-pwa.sh
```

`--socket PATH` or `CODEXPILOT_SOCKET` overrides the existing daemon socket. Use only disposable workspaces for mutating verification. See [ROADMAP](ROADMAP.md), [acceptance](docs/ACCEPTANCE.md), [architecture](docs/ARCHITECTURE.md), [protocol](docs/PROTOCOL.md), [security](docs/SECURITY.md), and [Phase 0/1 report](docs/PHASE_01_REPORT.md). Cloud relay, Tailscale, hosted deployment, multi-host operation, and other alternative connection methods are deferred.

For Phase 4F's sanitized native telemetry comparison, use the read-only harness with a disposable directory:

```sh
workspace=$(mktemp -d /tmp/codexpilot-phase4f-readonly-XXXXXX)
cargo run --locked --bin phase04f_telemetry_acceptance -- --workspace "$workspace" --read-only
rmdir "$workspace"
```

The harness does not create a session in read-only mode and prints no account IDs, thread IDs, paths or raw daemon payloads. The mutation mode is reserved for a dedicated disposable workspace and one harmless no-tools turn.

Native safety limits are deliberate: unloaded-session ownership has not been certified against daemon-wide concurrent ownership, so resume never implicitly starts a turn and reconciles exact identity. Image inputs use native `localImage` files with bounded temporary storage; selected UTF-8 text formats use an explicitly labeled text-input fallback. The read-only changes panel runs a fixed, bounded Git command with isolated configuration. The local queue is manual-only, per-session, durable in browser storage and stops on uncertainty; it never auto-executes or retries. Web Push is opt-in and server-side, but physical background/closed-PWA delivery remains an evidence gate; multi-host control remains direct-origin navigation rather than a proxy.
