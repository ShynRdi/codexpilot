# Development roadmap

The roadmap is the source of truth. Implementation, tests and real-host acceptance are separate gates. Do not claim a phase is complete without evidence. Keep later phases in order; security prerequisites apply from the beginning.

| Phase | Scope | Status |
|---|---|---|
| 0 | Technical Proof of Concept | PASS — disposable real-host two-client acceptance complete |
| 1 | Core Engine | PASS — automated and real-host lifecycle gates complete |
| 2 | Mobile PWA | Planned |
| 3 | Remote Access & Security | Planned |
| 4 | Advanced Features | Planned |
| 5 | Open Source Release | Planned |

## Phase 0 — Technical Proof of Concept
- [x] Confirm an existing running managed daemon and a TUI socket connection on target Linux host (operator diagnostics).
- [x] Compile and run client against existing Unix socket; initialize successfully.
- [x] List loaded thread IDs and match the exact dedicated acceptance thread.
- [x] Attach second client to the same ID, receive live events and send harmless prompts to the dedicated test thread; confirm peer event delivery.
- [x] Disconnect the observer without stopping the original client/daemon; confirm the original client remains available and capture sanitized acceptance evidence.

## Phase 1 — Core Engine
- [x] Pass unit and mock integration tests, including pagination, errors, disconnect and event isolation.
- [x] Discover stored and daemon-loaded sessions; preserve identity, group by exact cwd, expose unknown metadata.
- [x] Verify live status, paginated history and attach to loaded thread.
- [x] Verify task start, steer with expected turn ID, interrupt with exact turn ID, stale-turn rejection, and live events in the dedicated test thread.
- [x] Ensure no automatic approval, reconnect/retry of writes, daemon restart or implicit offline resume. Explicit offline resume is refused because safe ownership checks are unavailable.
- [x] Verify against target CLI version and document unsupported methods, recovery, approval routing, and limitations.

### Target-host evidence — 2026-11-30

Operator log, Debian 13, Codex CLI/app-server 0.172.0, initial source commit `81f6827`: build PASS; 4 unit + 1 mock integration test PASS; Clippy PASS; real daemon handshake PASS; 16 discovered threads across 4 workspaces, 1 daemon-loaded, no unresolved loaded IDs. Active status including waiting-on-approval observed. No real task mutation or two-client event delivery tested yet. Remaining error/disconnect coverage and explicit offline-resume safety are not certified. Do not attach to or disturb the existing approval-pending session during acceptance.

Finalization evidence: 6 unit + 7 disposable mock Unix-socket integration tests PASS; concurrent request correlation, notification interleaving, cursor-loop protection, RPC errors, identity checks, explicit new-thread behavior, stale-turn refusal, malformed transport, clean disconnect, no retry after an uncertain mutation response, and fail-closed server requests are covered. The disposable real-host harness passed on the hardened PR: explicit creation, loaded discovery, bootstrap, exact cross-client attachment, completed output, bidirectional events, exact steer, exact interrupt with interrupted completion, stale-turn rejection, observer disconnect with original-client availability, and read-only legacy history. `thread/start` zero-turn cross-client resume is rejected by the 0.172.0 daemon, so the harness bootstraps one harmless completed turn before attachment; this is documented rather than hidden. Unloaded-session resume remains intentionally refused and is deferred to Phase 4. See docs/PHASE_01_REPORT.md.

## Phase 2 — Mobile PWA
- Axum API boundary and authenticated event stream, React/TypeScript/Vite PWA, responsive directory/session dashboard, chat and task controls, history and diffs. No remote exposure until security gate.

## Phase 3 — Remote Access & Security
- Private transport, HTTPS, pairing/authentication, scoped access, approval handling, audit and revocation, threat model and abuse tests. Never expose raw daemon or bypass native approvals.

## Phase 4 — Advanced Features
- Multi-host, notifications, Git, task queue, usage, reconnect/reconciliation, durable event handling, and unloaded-session resume only after ownership and concurrent-writer guarantees exist.

## Phase 5 — Open Source Release
- Installer, documentation, CI, integration tests, packaging, license selection, security review, signed releases and public GitHub publication.
