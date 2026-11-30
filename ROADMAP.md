# Development roadmap

The roadmap is the source of truth. Implementation, tests and real-host acceptance are separate gates. Do not claim a phase is complete without evidence. Keep later phases in order; security prerequisites apply from the beginning.

| Phase | Scope | Status |
|---|---|---|
| 0 | Technical Proof of Concept | Core implementation PASS; disposable two-client TUI acceptance pending |
| 1 | Core Engine | Automated gates PASS; real-host mutation and legacy-history acceptance pending |
| 2 | Mobile PWA | Planned |
| 3 | Remote Access & Security | Planned |
| 4 | Advanced Features | Planned |
| 5 | Open Source Release | Planned |

## Phase 0 — Technical Proof of Concept
- [x] Confirm an existing running managed daemon and a TUI socket connection on target Linux host (operator diagnostics).
- [x] Compile and run client against existing Unix socket; initialize successfully.
- [ ] List loaded thread IDs and match an actual TUI thread (loaded ID discovered; direct TUI identity confirmation pending).
- [ ] Attach second client to same ID, receive live events and send a harmless prompt to a dedicated test thread; confirm original TUI sees it.
- [ ] Disconnect client without stopping original TUI/daemon; capture sanitized acceptance evidence.

## Phase 1 — Core Engine
- [x] Pass unit and mock integration tests, including pagination, errors, disconnect and event isolation.
- [x] Discover stored and daemon-loaded sessions; preserve identity, group by exact cwd, expose unknown metadata.
- [x] Verify live status, paginated history and attach to loaded thread.
- [ ] Verify task start, steer with expected turn ID, interrupt with exact turn ID, and live events in test thread.
- [x] Ensure no automatic approval, reconnect/retry of writes, daemon restart or implicit offline resume. Explicit offline resume is refused because safe ownership checks are unavailable.
- [x] Verify against target CLI version and document unsupported methods, recovery, approval routing, and limitations.

### Target-host evidence — 2026-11-30

Operator log, Debian 13, Codex CLI/app-server 0.172.0, initial source commit `81f6827`: build PASS; 4 unit + 1 mock integration test PASS; Clippy PASS; real daemon handshake PASS; 16 discovered threads across 4 workspaces, 1 daemon-loaded, no unresolved loaded IDs. Active status including waiting-on-approval observed. No real task mutation or two-client event delivery tested yet. Remaining error/disconnect coverage and explicit offline-resume safety are not certified. Do not attach to or disturb the existing approval-pending session during acceptance.

Finalization evidence: 6 unit + 6 disposable mock Unix-socket integration tests PASS; concurrent request correlation, notification interleaving, cursor-loop protection, RPC errors, identity checks, explicit new-thread behavior, stale-turn refusal, malformed transport, clean disconnect and no retry after an uncertain mutation response are covered. `thread/start` is explicit. Unloaded-session resume remains intentionally refused. The pre-hardening operator smoke subsequently demonstrated same-thread attachment, remote task completion and receipt of a TUI-originated task with live events. Original TUI rendering of the remote turn and safe disconnect were not independently evidenced. The hardened PR still requires disposable-TUI acceptance, including steer/interrupt and legacy history. See docs/PHASE_01_REPORT.md.

## Phase 2 — Mobile PWA
- Axum API boundary and authenticated event stream, React/TypeScript/Vite PWA, responsive directory/session dashboard, chat and task controls, history and diffs. No remote exposure until security gate.

## Phase 3 — Remote Access & Security
- Private transport, HTTPS, pairing/authentication, scoped access, approval handling, audit and revocation, threat model and abuse tests. Never expose raw daemon or bypass native approvals.

## Phase 4 — Advanced Features
- Multi-host, notifications, Git, task queue, usage, reconnect/reconciliation and durable event handling.

## Phase 5 — Open Source Release
- Installer, documentation, CI, integration tests, packaging, license selection, security review, signed releases and public GitHub publication.
