# Issue #20 implementation ledger

This is the progress ledger for the Universal CodexPilot 2.0 mission. It is
deliberately separate from raw logs and credentials. It records only sanitized
metadata, reproducible commands and evidence classifications.

## Baseline — 2026-12-08

- Repository: `ShynRdi/codexpilot`; isolated branch:
  `feature/issue-20-universal-codexpilot`.
- Working tree was clean at start and based on PR #19 head `fe4b9ca`.
- GitHub issue #20 is open with no comments. PR #19 is open, draft, unmerged,
  mergeable/clean, and targets `main`; its head is the issue's stated verified
  candidate. `main` is v1.0.2 at `5048198`.
- Existing release inventory was inspected; v1.0.0 and the v1.0.2 main line are
  published/verified according to the repository release documents. No release
  action was taken.
- Review handoff: draft dependent PR #21,
  `https://github.com/ShynRdi/codexpilot/pull/21`, targets the PR #19 branch and
  references issue #20. It is intentionally not merged.
- Latest pushed implementation head: `5abdace`
  (`feature/issue-20-universal-codexpilot`); it includes the CI/startup fixes,
  legacy ACP mutation closure, durable turn/session coordinator, normalized ACP
  event journal and replay, capability-aware ACP resume, restricted local
  pairing management with QR output, unified ACP conversation controllers, and
  the interactive setup ownership guard.
  PR #21 remains open, draft, mergeable and based on PR #19's branch.
- Phase 00 artifacts were persisted in the repository: this ledger, the master
  roadmap section, platform/agent/connection/design/acceptance matrices, and
  the architecture extension.
- The consolidated `scripts/verify-phase01.sh` gate passed after the new code:
  25 library tests, 21 server tests, 7 disposable mock-daemon socket tests,
  Clippy, release build and diff checks.
- Frontend gates passed: TypeScript typecheck, Vite production build, 11/11
  push regression scenarios, 11/11 Chromium responsive states, and the real
  service-worker lifecycle fixture. The local browser fixtures ran with the
  permission required to bind their disposable loopback servers.

## Evidence ledger

| Phase | Status | Evidence / limitation |
| --- | --- | --- |
| U00 | PASS | Repository and GitHub audit recorded above; architecture artifacts present. |
| U01 | PASS | Hosted native run `48151854728` executed compiled code on Linux x86_64/ARM64, macOS x86_64/ARM64 and Windows x86_64/ARM64. All six jobs passed, including deterministic ACP tests and the Windows PowerShell installer fixture. |
| U02 | PASS | `scripts/install.ps1` performs local ZIP checksum verification and staged rollback-safe replacement. The hosted Windows x86_64 and ARM64 jobs passed fresh, repeat, invalid-checksum and rollback-guard coverage. |
| U03 | IN PROGRESS | Existing loopback, trusted HTTPS, pairing, revocation and WebSocket origin gates are preserved. Setup is interactive or flag-driven; QR uses `qrcode 0.14.1`, an HTTPS fragment, and a restricted Unix management socket. Windows named-pipe ACL management and real provider credentials remain open. |
| U04 | IN PROGRESS | Exact provider/instance/session identity is represented by `SessionRouter`, `AcpManager`, durable creation reservations and `TurnCoordinator`. Legacy ACP prompt/cancel/close/create mutations return structured HTTP 410; native Codex v2 mutations return 422 `NATIVE_V2_NOT_SUPPORTED` and v1 semantics remain unchanged. |
| U05 | IN PROGRESS | Bounded ACP JSON-RPC stdio runtime negotiates, creates/loads sessions, prompts, streams notifications and permissions, cancels and fails pending work on disconnect. Durable v2 migration adds atomic active-turn uniqueness, request idempotency, creation operations, monotonic event counters, normalized replay, snapshots and explicit resume/load. Real third-party acceptance remains open. |
| U06 | IN PROGRESS | OpenCode, GitHub Copilot CLI and Gemini CLI now have fixed documented ACP launch arguments; generic ACP is operator-configurable, Claude remains explicitly non-ACP/unsupported, and unverified providers remain disabled. Real authenticated execution is not tested without disposable accounts. |
| U07 | PASS | Shared Codex/ACP controller types, unified session catalog, primary ACP Conversation, permission cards, common agent/workspace New Session flow and safe fragment pairing UI are committed. Agent Monitor now creates through v2 and opens the shared conversation. Hosted Chromium, Firefox and WebKit jobs pass; local Firefox expanded matrix is 160/160 PASS with inspected screenshots. |
| U08 | IN PROGRESS | Existing v1 security gates are preserved; 2.0 provider/process failure injection remains. |
| U09 | NOT STARTED | Release requires all prior gates and explicit owner authorization. |

## Baseline command results

- `cargo fmt --all -- --check`: PASS before implementation.
- Library/server unit tests: PASS, 16 + 21 tests.
- Mock Unix-socket integration tests: PASS with approved elevated permission;
  the default sandbox alone cannot bind their disposable sockets (`EPERM`).
- Frontend typecheck/build: PASS after the ACP/server/UI milestone.
- Managed ACP integration: PASS, `cargo test --locked --test acp_runtime -- --nocapture` (2 tests).
- Current full Rust acceptance after the management-socket and Windows-fixture
  fixes: PASS with elevated disposable-socket permission — 34 library tests,
  21 server tests, 2 ACP fixture tests, 7 mock-daemon tests and 1 packaged
  universal HTTP/WebSocket test (65 executed tests total);
  `cargo clippy --locked --all-targets -- -D warnings`: PASS.
- Packaged no-Codex startup fixture: PASS (`scripts/test-no-codex-startup.sh`).
- Packaged universal HTTP/WebSocket acceptance: PASS, one disposable test
  (`tests/universal_http.rs`) starts the compiled server without Codex, pairs
  through the restricted local management socket, creates and prompts a real
  ACP fixture session, resolves its permission, receives normalized streaming
  events, and verifies durable snapshot history.
- Hosted PR #21 final implementation run `48151854665`/`48151854728`:
  release validation, Rust CI, advisories, policy, secret scan, repository
  hygiene, package/install, Linux compatibility, all seven Linux portability
  distributions, packaged backend/final acceptance, and Chromium/Firefox/WebKit
  UI jobs PASS. All six native architecture jobs PASS in `48151854728`.
  Earlier failures were fixed rather than suppressed: PowerShell checksum scalar
  handling, Windows fixture Clippy violations, missing generated web-root
  assumptions, and macOS SUN_LEN socket-path length.
- Current frontend acceptance after Agent Monitor v2 wiring:
  `corepack npm --prefix web run typecheck`: PASS; Vite production build:
  PASS.
- Local Playwright 1.57.0 matrix: 304 PASS, 0 FAIL, 1 BLOCKED across
  Chromium/Firefox and the full configured viewport/case matrix; the blocked
  case is WebKit startup because this host lacks `libwoff2dec.so.1.0.2`.
  Screenshots and reports are in `/tmp/codexpilot-ui-all` and were visually
  inspected for representative mobile conversation, desktop Connectivity and
  desktop navigation screens.
- Rust all-target compile and Clippy: PASS after the ACP server/runtime milestone.
- CLI setup smoke: PASS for `setup --provider tailscale-serve`, `connect status` and `connect doctor` using an isolated temporary configuration.
- PowerShell installer execution: NOT_TESTED locally (`pwsh` is unavailable); deterministic fixture is queued in the native Windows workflow.
- Local Playwright 1.57.0 screenshot run: 304 PASS, 0 FAIL, 1 BLOCKED;
  WebKit could not launch because the host lacks `libwoff2dec.so.1.0.2`.
- Post-UI-change Firefox matrix: 152 PASS, 0 FAIL, 2 BLOCKED; the blocked
  startup entries are local Chromium sandbox and WebKit host-library failures
  from the multi-browser invocation. The Firefox screenshot/report set is in
  `/tmp/codexpilot-ui-final` and was visually inspected for the mobile
  conversation layout.
- Expanded Firefox matrix after the common managed New Session flow: 160 PASS,
  0 FAIL, 0 BLOCKED across the full eight-viewport matrix. The focused managed
  session scenario verifies agent selection, approved-root selection,
  `/api/v2/sessions` creation and opening the shared Conversation. Its
  inspected screenshot is in `/tmp/codexpilot-ui-unified` and the full report
  is in `/tmp/codexpilot-ui-expanded`.
- `cargo audit --no-fetch --stale`: PASS with one existing allowed unmaintained warning
  (`rustls-pemfile` RUSTSEC-2025-0134; no fixed upgrade available).
- `cargo deny check`: NOT_COMPLETED because the sandbox cannot acquire the global
  advisory cache lock; npm audit is similarly NOT_COMPLETED because the registry is
  unavailable from this environment.
- Focused post-change Rust checks: PASS, 25 library and 21 server tests; Clippy
  PASS. Consolidated Phase 0/1 verification is PASS.

## Current release-gate disposition

The implementation branch is reviewable and all configured hosted CI gates are
green for the implementation head `5abdace`. It is not being declared a release
or merged. Windows local-management ACL implementation, WSL2 and physical-device
evidence, real third-party authenticated agent sessions, external tunnel/provider
credentials and lifecycle acceptance, and explicit owner release authorization
remain open.

## Safety boundaries

No auth file, credential, raw transcript, private path, production service,
native daemon, public tunnel, release, issue state or pull request merge has
been modified. Native mutations remain opt-in and test-only.

## Sprint 03 — agent integrations and connectivity closure

Implementation head for this sprint is intentionally uncommitted until the
three reviewable commit groups are assembled. The working changes add:

- versioned built-in manifests under `resources/agents/` for Codex, Claude
  Code, OpenCode, GitHub Copilot CLI, Antigravity CLI, Gemini CLI, Cursor
  Agent, Qwen Code, Hermes Agent and Custom ACP;
- fixed, non-shell launch contracts and host-local `agents` management
  commands, including no-prompt version/ACP-handshake probing;
- negotiated capability reporting that does not infer controls from provider
  names or executable presence;
- explicit Gemini legacy ACP configuration, scoped Tailscale route removal,
  owned Cloudflare child supervision, transactional connection switching and a
  current-user ACL-protected Windows pairing pipe;
- provider-neutral Agents UI cards showing availability, authentication,
  evidence, limitations and negotiated capability state.

Evidence for this sprint:

- 40 Rust library tests and 21 Rust binary tests pass locally.
- Every non-native manifest launch mapping is covered by a deterministic unit
  contract test; the existing executable ACP fixture remains the runtime
  integration evidence for managed ACP.
- Frontend TypeScript and Vite production build pass using the checked-in
  `web/node_modules` toolchain.
- Windows target checking is blocked locally after dependency build scripts
  require the unavailable `x86_64-w64-mingw32-gcc`; native Windows execution
  remains a hosted-runner gate.
- No real third-party agent account, paid model request, Tailscale account,
  Cloudflare credential, public tunnel, macOS host or physical device was used.

Remaining Sprint 03 blockers are real-agent handshake/session evidence, native
Windows/macOS execution evidence, and cross-process Cloudflare lifecycle
ownership. These are recorded as NOT_TESTED/BLOCKED rather than inferred from
manifests or command plans.

## Sprint 04A — release-candidate acceptance

- The Cloudflare lifecycle ownership defect was fixed in commit `c99648a`.
  Managed resources now persist a random owner token, process creation
  identity, executable fingerprint and exact structured arguments. A later
  CodexPilot invocation stops a process only after all ownership checks pass;
  PID alone is never sufficient.
- The isolated harness is `scripts/release-candidate-acceptance.sh`. Its
  committed-source run is recorded in `RELEASE_ACCEPTANCE.md` and
  `/tmp/codexpilot-release-acceptance-c99648a/summary.md`.
- The committed-source harness passed Rust formatting/check/Clippy, 41 library
  tests, 21 binary tests, ACP fixtures, packaged backend acceptance, frontend
  typecheck/build, responsive/push/Service Worker fixtures, agent manifest
  mapping, five connectivity tests, cargo-audit and cargo-deny.
- Final focused UI evidence passed 80/80 dark Chromium/Firefox scenarios and
  30/30 light Chromium/Firefox scenarios. Representative screenshots were
  visually inspected. WebKit startup is BLOCKED by the host dependency
  `libwoff2dec.so.1.0.2`, with evidence in
  `/tmp/codexpilot-ui-rc-webkit/report.json`.
- Real-agent and real-connectivity operator runbooks are now persisted as
  `REAL_AGENT_ACCEPTANCE.md` and `REAL_CONNECTIVITY_ACCEPTANCE.md`. No real
  account, paid request, public tunnel, production domain, physical device, or
  native daemon was touched.

## Targeted release-candidate corrections

- Corrected the Windows ownership implementation to use the pinned
  `PROCESS_SYNCHRONIZE` access-right constant, fixed the Windows executable
  discovery borrow, and restricted the Unix service-status helper to the
  platforms that compile it. The macOS service-status block now returns its
  final expression without an unnecessary `return`.
- Hardened `scripts/real-connectivity-acceptance.sh`: it requires an explicit
  existing isolated configuration, validates the requested provider before
  lifecycle mutation, rejects known production paths, records invocation-owned
  resources, and cleans up only those resources. Loopback now exercises an
  isolated backend, pairing, authenticated API access and WebSocket upgrade.
- Hardened `scripts/release-candidate-acceptance.sh` so failures and
  NOT_TESTED mandatory gates are retained in `summary.md` and produce a
  nonzero exit status. Packaged gates require explicit artifact/checksum paths;
  source-level tests are not represented as a fresh installation.
- Added `tests/acceptance/test_release_acceptance_scripts.sh`, covering missing
  configuration, provider mismatch, failed startup cleanup ownership and
  failed-gate reporting.
- Focused correction evidence: the script regression suite, Rust format/check/
  Clippy, 41 library and 21 binary tests, packaged HTTP/WebSocket acceptance,
  11 responsive viewports, 11 push scenarios, Service Worker acceptance,
  `cargo audit`, `cargo deny`, and the isolated loopback acceptance all pass.
  A host-built release archive was not accepted as portable because its glibc
  requirement is 2.39 versus the enforced 2.31 ceiling.
