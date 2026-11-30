# Development roadmap

The roadmap is the source of truth. Implementation, tests and real-host acceptance are separate gates. Do not claim a phase is complete without evidence. Keep later phases in order; security prerequisites apply from the beginning.

| Phase | Scope | Status |
|---|---|---|
| 0 | Technical Proof of Concept | Host daemon and TUI connection evidenced; protocol and two-client acceptance pending |
| 1 | Core Engine | Initial Rust implementation; compilation, integration and host acceptance pending |
| 2 | Mobile PWA | Planned |
| 3 | Remote Access & Security | Planned |
| 4 | Advanced Features | Planned |
| 5 | Open Source Release | Planned |

## Phase 0 — Technical Proof of Concept
- [x] Confirm an existing running managed daemon and a TUI socket connection on target Linux host (operator diagnostics).
- [ ] Compile and run client against existing Unix socket; initialize without starting another daemon.
- [ ] List loaded thread IDs and match an actual TUI thread.
- [ ] Attach second client to same ID, receive live events and send a harmless prompt to a dedicated test thread; confirm original TUI sees it.
- [ ] Disconnect client without stopping original TUI/daemon; capture sanitized acceptance evidence.

## Phase 1 — Core Engine
- [ ] Pass unit and mock integration tests, including pagination, errors, disconnect and event isolation.
- [ ] Discover stored and daemon-loaded sessions; preserve identity, group by exact cwd, expose unknown metadata.
- [ ] Verify live status, paginated history and attach to loaded thread.
- [ ] Verify task start, steer with expected turn ID, interrupt with exact turn ID, and live events in test thread.
- [ ] Ensure no automatic approval, reconnect/retry of writes, daemon restart or implicit offline resume. Implement explicit offline resume only after safe ownership checks.
- [ ] Verify against target CLI version and document unsupported methods, recovery, approval routing, and limitations.

## Phase 2 — Mobile PWA
- Axum API boundary and authenticated event stream, React/TypeScript/Vite PWA, responsive directory/session dashboard, chat and task controls, history and diffs. No remote exposure until security gate.

## Phase 3 — Remote Access & Security
- Private transport, HTTPS, pairing/authentication, scoped access, approval handling, audit and revocation, threat model and abuse tests. Never expose raw daemon or bypass native approvals.

## Phase 4 — Advanced Features
- Multi-host, notifications, Git, task queue, usage, reconnect/reconciliation and durable event handling.

## Phase 5 — Open Source Release
- Installer, documentation, CI, integration tests, packaging, license selection, security review, signed releases and public GitHub publication.
