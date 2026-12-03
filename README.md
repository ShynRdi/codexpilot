# CodexPilot

CodexPilot is a self-hosted, single-user mobile PWA for the existing Codex CLI app-server daemon. It uses the Rust core and documented Unix-socket WebSocket protocol; it never starts a second agent, scrapes a terminal, or exposes the raw daemon.

Phase 0 and Phase 1 are complete. Phase 2/direct-access Phase 3 implementation is on the development branch and remains subject to the live HTTPS/iPhone gate. Unloaded-session resume is intentionally deferred to Phase 4 because the documented protocol does not provide safe ownership and concurrent-writer guarantees.

The Phase 4 native capability slice is now version-matched to the installed Codex 0.173.0 app-server. The authenticated PWA exposes a searchable native command palette, model/reasoning discovery, future-turn plan/model settings, usage/status, compaction, goals, rename, fork, review, and read-only skills/MCP metadata. See [the Phase 4 audit](docs/PHASE_04_REPORT.md).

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

The UI discovers loaded and stored sessions, groups exact working directories, keeps same-directory sessions distinct, reads history, streams native events, submits tasks, steers and interrupts only the exact observed active turn, and shows tool activity and markdown/code output where the protocol exposes it. Stored unloaded sessions are read-only. Native approvals remain with Codex's TUI; Pilot never auto-approves or retries an uncertain mutation.

Pairing protects API and WebSocket routes, state-changing browser requests enforce same-origin checks, authentication is rate-limited, responses are non-cacheable, and service-worker caching is restricted to static shell assets. The service binds loopback by default and does not alter firewall, VPN, daemon, sandbox, or approval configuration.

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

Native safety limits are deliberate: stored-session resume, remote approval responses, global Codex configuration changes, arbitrary shell execution, file uploads, and background push notifications are not exposed. All uncertain mutations require reconciliation rather than automatic retry, and native approvals remain with the Codex TUI.
