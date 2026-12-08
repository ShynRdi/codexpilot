# Development roadmap

The roadmap is the source of truth. Implementation, tests and real-host acceptance are separate gates. Do not claim a phase is complete without evidence. Keep later phases in order; security prerequisites apply from the beginning.

## Universal CodexPilot 2.0 — issue #20 master roadmap

Issue #20 is the authoritative expansion roadmap for the next product line. The
existing phases below remain the verified v1/v1.0.x baseline and must not be
regressed. The 2.0 work is tracked in dependency order as U00–U09; a checked
box means the corresponding evidence is recorded in
[`docs/ISSUE_20_PROGRESS.md`](docs/ISSUE_20_PROGRESS.md), not that a design
document or mock is being treated as an implementation.

- [x] **U00 — Baseline and architecture:** current `main`, PR #19, release state,
  native protocol, current capabilities, and test boundaries audited; roadmap,
  matrices, design system and evidence ledger persisted.
- [ ] **U01 — Cross-platform runtime:** local transport, platform paths, service
  lifecycle and native-target evidence for Linux, macOS, Windows and WSL2.
- [ ] **U02 — Universal installer:** checksum-verified POSIX and PowerShell
  installation, idempotent upgrade/uninstall, doctor and rollback evidence.
- [ ] **U03 — Connection manager:** provider-neutral detection and guided,
  consent-gated connection lifecycle with secure pairing and WebSocket checks.
- [ ] **U04 — Universal agent core:** provider/instance/session identity and
  capability-driven routing while preserving exact Codex thread isolation.
- [ ] **U05 — ACP:** negotiated protocol surface, bounded messages, cancellation,
  backpressure and safe callbacks for compatible agents.
- [ ] **U06 — Agent integrations:** Codex preservation plus separately evidenced
  adapters; unsupported or blocked capabilities stay visible and disabled.
- [ ] **U07 — Premium UI/UX:** responsive, accessible, capability-driven surfaces
  and reviewed screenshot baselines across supported client families.
- [ ] **U08 — Security and reliability:** isolation, SSRF/path safety, resource
  limits, crash/reconnect and connection/provider failure testing.
- [ ] **U09 — Acceptance and release:** cross-browser/device/package/native
  matrix, performance evidence, reviewable PRs and explicit release approval.

The current branch is intentionally based on the verified PR #19 candidate
(`fe4b9ca`) so its UI regression suite and security corrections remain in scope.
No public exposure, production change, automatic merge, issue close, release
publication, or native-daemon restart is authorized by this roadmap.

| Phase | Scope | Status |
|---|---|---|
| 0 | Technical Proof of Concept | PASS — disposable real-host two-client acceptance complete |
| 1 | Core Engine | PASS — automated and real-host lifecycle gates complete |
| 2 | Mobile PWA | IMPLEMENTED — automated build and trusted direct HTTPS service; physical iPhone acceptance remains pending |
| 3 | Remote Access & Security | IMPLEMENTED DIRECT ACCESS BASELINE — loopback default, restricted Caddy HTTPS, pairing/auth, CSRF/origin checks, revocation and fail-closed approvals; physical iPhone trust/reachability remains an operator gate |
| 4 | Advanced Features | IN PROGRESS — Phase 4C reliability/productivity controls implemented; unloaded ownership and background delivery remain gated |
| 4F | Intelligence & Observability | IMPLEMENTED — native telemetry, local analytics, usage center and host/productivity observability; physical Usage visual acceptance remains separately tracked |
| 4G | Engineering Productivity | IMPLEMENTED — local prompt library, durable manual workflows, read-only GitHub metadata, shortcuts and productivity navigation; agent hierarchy remains protocol-limited |
| 4G.1 | Productivity Completion | IMPLEMENTED — read-only GitHub PR/CI metadata, exact-thread manual workflow steps, durable checkpoints, exact Quick Find navigation and version-matched native agent audit; physical/device gates remain separate |
| 4H | Connected Ecosystem | IMPLEMENTED — multi-device trust, direct host directory and standards-based Web Push; closed-PWA/native-event evidence and unified multi-host control remain gated/deferred |
| 4I | Final Quality Gate | COMPLETE — merged quality gate with documented accepted limitations |
| 5 | Open Source Release | PASS — v1.0.0 published; v1.0.1 Linux portability maintenance release under review |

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
- [x] Ensure no automatic approval, mutation retry, daemon restart or implicit resume. Explicit resume reconciles exact identity but does not claim daemon-wide ownership.
- [x] Verify against target CLI version and document unsupported methods, recovery, approval routing, and limitations.

### Target-host evidence — 2026-11-30

Operator log, Debian 13, Codex CLI/app-server 0.172.0, initial source commit `81f6827`: build PASS; 4 unit + 1 mock integration test PASS; Clippy PASS; real daemon handshake PASS; 16 discovered threads across 4 workspaces, 1 daemon-loaded, no unresolved loaded IDs. Active status including waiting-on-approval observed. No real task mutation or two-client event delivery tested yet. Remaining error/disconnect coverage and explicit offline-resume safety are not certified. Do not attach to or disturb the existing approval-pending session during acceptance.

Finalization evidence: 6 unit + 7 disposable mock Unix-socket integration tests PASS; concurrent request correlation, notification interleaving, cursor-loop protection, RPC errors, identity checks, explicit new-thread behavior, stale-turn refusal, malformed transport, clean disconnect, no retry after an uncertain mutation response, and fail-closed server requests are covered. The disposable real-host harness passed on the hardened PR: explicit creation, loaded discovery, bootstrap, exact cross-client attachment, completed output, bidirectional events, exact steer, exact interrupt with interrupted completion, stale-turn rejection, observer disconnect with original-client availability, and read-only legacy history. `thread/start` zero-turn cross-client resume is rejected by the 0.172.0 daemon, so the harness bootstraps one harmless completed turn before attachment; this is documented rather than hidden. Unloaded-session resume remains intentionally refused and is deferred to Phase 4. See docs/PHASE_01_REPORT.md.

## Phase 2 — Mobile PWA
- [x] Axum API boundary and authenticated, exact-thread WebSocket event stream.
- [x] React/TypeScript/Vite/Tailwind PWA with manifest, standalone metadata, service worker and application icons.
- [x] Responsive directory/session dashboard, history, markdown/code messages, tool activity, task send, exact-turn steer and interrupt, stored-history read-only state.
- [x] Single Rust service serves the compiled frontend and proxies only documented daemon operations.
- [ ] Real iPhone Safari acceptance over the selected VPN interface and trusted HTTPS certificate.

## Phase 3 — Remote Access & Security
- [x] Loopback-by-default binding, explicit private-interface configuration, pairing authentication, authenticated API/WebSocket, same-origin mutation checks, rate limiting, revocation, security headers and minimal audit events.
- [x] Native approval routing remains fail-closed; raw daemon and shell endpoints are not exposed.
- [x] Operator-selected private interface, trusted local-CA reverse proxy, IP-SAN verification and persistent HTTPS service.
- [ ] Physical iPhone root trust, VPN reachability, pairing and Add to Home Screen acceptance.
- Alternative cloud/relay/Tailscale connection methods remain deferred; no hosted service or paid dependency is required.

## Phase 4 — Advanced Features
- [x] Audit installed Codex CLI/app-server 0.173.0 and generate version-matched schemas.
- [x] Add typed allow-listed command registry and searchable authenticated command palette.
- [x] Add native model/reasoning discovery, future-turn settings, status/usage, compaction, plan mode, goals, rename, fork and review controls.
- [x] Add same-connection command/file approval routing with exact request/thread/turn identity; permission and other-client requests remain fail-closed.
- [x] Add bounded native image inputs, selected UTF-8 text fallback, workspace-safe native file listing/preview and read-only Git changes inspection.
- [x] Add reconnect/reconciliation UI and extended typed command palette surfaces.
- [x] Add centralized same-connection approval inbox, bounded Quick Find, per-session draft preservation and a manual local task queue with explicit one-shot execution.
- [x] Add foreground status-change notifications with local deduplication; no sensitive content is sent outside the authenticated application.
- [ ] Enable unloaded-session resume only after native ownership and concurrent-writer guarantees are established.
- [x] Implement opt-in standards-based Web Push sender with persistent VAPID keys, strict endpoint policy and generic native-event payloads; physical delivery remains an operator gate.
- Multi-host, hosted relay, automatic task queues and alternative connection methods remain deferred.

## Phase 4F — Intelligence & Observability
- [x] Parse the installed 0.173.0 token-usage, account-usage and multi-bucket rate-limit schemas with typed DTOs.
- [x] Persist bounded telemetry metadata in a mode-0600 SQLite store with migrations, indexes and duplicate-safe turn observations.
- [x] Expose authenticated Usage Center data for native limits, locally observed tokens, daily/model/workspace breakdowns and host health.
- [x] Show context telemetry when the native thread reports compatible context measurements; never derive occupancy from lifetime totals.
- [x] Provide bounded native refresh, coverage labels and high-limit warnings without changing models, spending credits or retrying mutations.
- [x] Add mobile-responsive usage charts and explicit metadata-only telemetry disclosure.
- [x] Add focused telemetry unit coverage for duplicate events, non-overlapping token categories and multi-bucket separation.
- [x] Real-daemon read-only verification of native plan, distinct rate-limit bucket normalization, used/remaining percentages, window duration, reset epoch, daily usage bucket count and normalized persistence.
- [x] Representative real `thread/tokenUsage/updated` notification on one bounded disposable turn; schema-correct identity matching, parsing, duplicate handling, persistence and workspace/model attribution passed.
- [ ] Physical iPhone visual acceptance of the Usage Center; Chromium responsive coverage is automated, WebKit is unavailable on the Debian host.
- [x] Verified native historical account source semantics: date-keyed daily buckets and lifetime/peak/streak summary remain separate from local event analytics; no historical backfill is inferred into the local ledger.

## Phase 4G — Engineering Productivity
- [x] Add a separate mode-0600 productivity SQLite store with transactional migrations for prompts, workflow templates/executions, checkpoints, pinned sessions, favorite workspaces and recent local preferences.
- [x] Add authenticated Prompt Library CRUD, duplication, search, favorites/tags/categories, built-in templates, explicit variable resolution, insertion into the composer and sanitized JSON export.
- [x] Add authenticated manual Workflow Builder with built-in engineering workflows, durable execution snapshots, explicit checkpoints and conservative state transitions; native turns remain operator-submitted and are never automatically retried.
- [x] Add read-only GitHub Center metadata from a verified workspace origin and fixed Git invocation; GitHub PR/CI details remain unavailable when the authorized local GitHub CLI is absent.
- [x] Add local favorites, pinned sessions and bounded productivity Quick Find results without modifying native Codex history.
- [x] Add Agent Monitor capability disclosure; Codex 0.173.0 does not expose a stable agent hierarchy through CodexPilot's allow-listed event surface, so no agent relationships or metrics are fabricated.
- [x] Preserve Phase 4F telemetry, authentication, native session identity and all iOS responsive protections.
- [ ] Real authorized GitHub repository acceptance and physical iPhone acceptance remain operator gates; WebKit is unavailable on the Debian build host.

## Phase 4G.1 — Productivity Completion
- [x] Extend the verified GitHub workspace integration with bounded read-only pull request, CI, issue and release metadata through the local authenticated GitHub CLI.
- [x] Execute one workflow step explicitly against the exact selected thread, persist the returned turn ID, reconcile terminal native events and fail closed on uncertain outcomes.
- [x] Persist operator checkpoints transactionally and reject duplicate claims or stale workflow-step execution.
- [x] Extend Quick Find with live sessions and the typed command registry; navigate results to exact session, prompt and workflow identities.
- [x] Audit Codex 0.173.0 agent metadata and subagent event schemas; expose only sanitized read-only records and keep unsupported controls disabled.
- [x] Preserve Phase 4F telemetry, authentication, iOS layout protections and mode-0600 local stores.
- [x] Run 34 Rust tests, TypeScript/build, Clippy and 11/11 Chromium responsive states.
- [ ] Real disposable native workflow-step execution and physical iPhone acceptance remain operator gates; WebKit is unavailable on the Debian build host.

## Phase 4H — Connected Ecosystem
- [x] Add versioned authentication migration from the legacy single-device record, preserving the existing cookie through a hashed device verifier and a restrictive one-time backup.
- [x] Add independently revocable device records, names, timestamps, pairing-code expiry/attempt limits, device limits and metadata-only security events.
- [x] Add authenticated device management, additional-device pairing, individual revocation, revoke-other and explicit revoke-all operations.
- [x] Close authenticated event WebSockets after device revocation and keep native Codex turns independent from browser trust changes.
- [x] Add persistent host identity metadata and a local host directory that switches direct HTTPS origins without proxying or sharing credentials.
- [x] Add authenticated, allow-listed push subscription storage, persistent VAPID key management, encrypted generic server-side event delivery and a privacy-preserving service-worker handler; physical iPhone delivery remains an operator gate.
- [x] Add device, host, connectivity, notification and security-activity UI surfaces while preserving the existing premium mobile layout.
- [x] Add focused migration, credential isolation, pairing, endpoint validation and existing regression coverage.
- [ ] Verify additional-device pairing and revocation on the deployed iPhone, physical closed-PWA push delivery, and any second real host; these remain operator gates.
- [ ] Unified simultaneous multi-host control and a relay remain deferred because browser origin and trust boundaries are not safely satisfied by a generic proxy.

## Phase 5 — Open Source Release
- [x] Create a versioned release branch, portable user-level service template, checksum-verified installer, package verifier and isolated installer smoke checks.
- [x] Replace internal onboarding copy with public product positioning, requirements, security boundaries, platform evidence and honest limitations.
- [x] Add public installation, configuration, troubleshooting, upgrade, uninstall, backup, development, testing, support and community documents.
- [x] Add `codexpilot --version`, CodexPilot-only lifecycle commands and a secret-free `doctor` diagnostic.
- [x] Add release packaging, SHA-256 manifest generation, public/built JavaScript syntax gates and release workflow inputs without publishing artifacts.
- [ ] Complete advisory/license/third-party review and obtain operator approval for the project license.
- [ ] Remediate or explicitly approve reachable Git history containing workstation-specific deployment addresses; no history rewrite is performed automatically.
- [ ] Create a public tag/release only after explicit operator authorization.

Future candidates, not part of v1.0.0: Mission Control 2.0, project roadmap/Kanban, Engineering Orchestrator, Time Machine, Code Review Studio, Live Application Preview, Artifact Center, Project Intelligence, Session Handoff, Automation Scheduler, Parallel Worktree Manager, Voice Commands, Infrastructure Monitor, Test Center, Release Center, MCP/Skills Center, Model Advisor, Session Replay, Backup and Sync, and Plugin Ecosystem.
