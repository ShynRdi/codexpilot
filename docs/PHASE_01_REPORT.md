# Phase 0/1 engineering report

Date of this report: 2026-11-30.

## Repository validation

| Gate | Result | Evidence |
|---|---|---|
| Rust format | AUTOMATED TEST PASS | `cargo fmt --all -- --check` completed without changes |
| Unit tests | AUTOMATED TEST PASS | 6 passed |
| Mock Unix-socket integration | AUTOMATED TEST PASS | 7 passed |
| Clippy | AUTOMATED TEST PASS | `cargo clippy --locked --all-targets -- -D warnings` passed |
| Release build | AUTOMATED TEST PASS | `cargo build --locked --release` completed successfully |
| Diff whitespace | AUTOMATED TEST PASS | `git diff --check` completed successfully |

The automated suite covers request correlation, concurrent callers, notification interleaving, pagination cursor loops, RPC errors, identity mismatches, explicit new threads, stale turn actions, malformed transport, clean disconnect, and no retry after an uncertain mutation response. It uses disposable mock Unix sockets and no Codex credentials or private session data.

## Follow-on PWA/direct-service evidence

On 2026-11-30, the production Vite build completed successfully. The locked Rust suite passed 17 tests: 6 core unit tests, 4 authenticated-service safety unit tests, and 7 mock Unix-socket integration tests. Locked Clippy, the optimized Rust release build, formatting and whitespace checks also passed.

The live release service connected to the existing daemon without restarting it. The consolidated PWA check passed health, one-time pairing, authenticated API discovery, authenticated WebSocket upgrade, session grouping, one harmless task in a generated disposable workspace, completion history retrieval, exact disposable-thread archive cleanup, and device-token revocation. Sanitized discovery aggregate was 6 workspaces and 18 sessions in the initial run; a later disposable run showed 7 workspaces and 19 rows before its exact cleanup. No real project session was mutated.

The user-level systemd service is enabled and active on loopback port 8787. Its default config is persistent and mode 0700/0600 at runtime; the service uses no cloud account, paid hosting, firewall change or VPN reconfiguration. The inspected host candidates were recorded in `docs/ACCEPTANCE.md`; the service was intentionally not bound to a guessed VPN interface.

The final direct-access deployment uses an official checksum-verified Caddy static binary installed in the user-local bin directory. Caddy is enabled as a second user service, binds only to the confirmed `enp2s0` private address on port 8443, uses a persistent local CA, and proxies to loopback. The public root certificate was exported separately; its SHA-256 fingerprint was verified locally. Trusted HTTPS health, IP SAN, protected-route rejection, WebSocket proxy rejection without pairing, manifest, service-worker and no-store API checks passed. Physical iPhone root trust, VPN reachability from the device, pairing and Add to Home Screen remain operator actions.

## Hardened real-host acceptance

On 2026-11-30, `scripts/accept-phase01-real.sh` passed against the existing Codex CLI/app-server 0.172.0 daemon using a generated 0700 temporary workspace and two independent clients. The harness created and discovered a dedicated thread, completed one bootstrap turn, attached the second client by exact ID, verified harmless completed output, bidirectional lifecycle events, exact active-turn steering, exact interruption with interrupted completion, stale-turn rejection, observer disconnect, continued original-client availability, and read-only legacy history through `thread/turns/list`. The harness archived only its own exact test thread after success. It emitted no private IDs, paths, prompts, history, or raw daemon messages.

The daemon rejected cross-client `thread/resume` immediately after a zero-turn `thread/start`; this was observed as a server RPC error. The harness now performs one harmless completed bootstrap turn before attachment, matching the durable-history requirement without weakening production attach behavior. Production still refuses unloaded-session resume and does not infer ownership from stored metadata.

Approval handling is fail-closed: the expanded mock test passed a server approval request and observed that it was surfaced without an automatic response. The live harness used no-tools prompts and therefore did not deliberately create an approval request or alter native approval routing.

## Real-host evidence available before this finalization

The repository already records Debian 13 / Linux x86_64 discovery evidence for Codex CLI/app-server 0.172.0: handshake, stored/loaded discovery, workspace grouping, status, history, loaded-thread attachment, and baseline build/lint. A subsequent operator-provided disposable-thread log on the pre-hardening baseline (2026-11-30) shows attachment to the exact existing TUI thread, a successful remote turn (PILOT_REMOTE_OK), a TUI-originated turn received by the attached pilot (PILOT_SYNC_OK), streaming message deltas, active/idle transitions, completed turns and token usage. Both turns used the same thread identity. The log does not independently show the original TUI rendering the remote turn or survival after client quit. This evidence is historical and does not replace acceptance of the hardened PR head. No raw identifiers, paths or private logs are retained here.

## Finalization read-only host check

On 2026-11-30, the installed CLI and managed daemon both reported 0.172.0. CodexPilot's documented read-only commands completed without restarting or mutating the daemon: handshake `ok`, 3 loaded IDs, 6 workspace groups, 18 discovered rows, 0 unresolved loaded IDs, `snapshotMayRace: false`, one status read, and one history read returning 125 turns. No IDs, paths, prompts, or raw events were recorded here. No existing session was attached or mutated.

## Current verdict

- Phase 0: PASS. The dedicated two-client real-host acceptance and historical TUI smoke evidence cover the shared-daemon proof of concept; optional TUI rendering/survival observation remains available in the consolidated script.
- Phase 1: PASS. Automated, real-host lifecycle, stale-action, approval-routing, and legacy-history gates passed on the hardened branch.
- Offline resume: DEFERRED TO PHASE 4. It is not implemented because ownership and concurrent-writer safety cannot be established.
- Phase 2/direct-access implementation handoff: the authenticated single-service Axum API, exact-thread WebSocket stream, React/Vite/Tailwind PWA, manifest/service worker, pairing/revocation, and systemd user unit are implemented on the follow-on branch. Automated frontend build and local service acceptance are required before merging that branch. Trusted HTTPS and physical iPhone reachability remain `MANUAL ACCEPTANCE REQUIRED`, not fabricated as a Phase 2/3 PASS.
