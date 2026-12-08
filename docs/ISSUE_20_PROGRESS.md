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
- Latest pushed implementation head: `480d9d4`
  (`feature/issue-20-universal-codexpilot`); it includes the prior `f327b1f`
  runtime/UI slice and the Windows fixture correction. The current slice extends
  exact multi-provider routing, configured-root enforcement, v2 pagination,
  close-state persistence, permission validation and Agent Monitor instance
  selection.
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
| U01 | IN PROGRESS | `platform` and `transport` modules centralize application paths, endpoint override, service-manager metadata and Unix/named-pipe target seams. `.github/workflows/native-platform.yml` now requests native Linux/macOS/Windows x86_64 and ARM64 hosted runners, builds release binaries and executes them; hosted evidence is still pending. |
| U02 | IN PROGRESS | Existing checksum-safe POSIX installer is preserved. `scripts/install.ps1` performs local ZIP checksum verification and staged rollback-safe replacement; `scripts/test-installer.ps1` now covers fresh/repeat/checksum/rollback cases, but PowerShell execution remains pending on a Windows runner. |
| U03 | IN PROGRESS | Existing loopback, trusted HTTPS, pairing, revocation and WebSocket origin gates are preserved. `codexpilot setup`, `connect status`, `connect doctor`, explicit `connect start/stop`, `pair --new` and `pair --qr` are implemented with secret-free persisted connection setup and allow-listed provider commands. Real provider credentials/login and public exposure remain untested. |
| U04 | IN PROGRESS | Exact provider/instance/session identity is represented by `SessionRouter` and the managed server registry. The current slice routes configured ACP providers by exact instance, reserves per-session capacity, and rejects unconfigured instances; native Codex routing remains unchanged. |
| U05 | IN PROGRESS | Bounded ACP JSON-RPC stdio runtime now negotiates, creates/loads sessions, prompts, streams notifications and permission requests, cancels and fails pending work on disconnect. Deterministic executable fixture and two-provider isolation integration tests pass. Configured workspace roots are now enforced before spawn. Backpressure and real third-party acceptance remain open. |
| U06 | IN PROGRESS | OpenCode, GitHub Copilot CLI and Gemini CLI now have fixed documented ACP launch arguments; generic ACP is operator-configurable, Claude remains explicitly non-ACP/unsupported, and unverified providers remain disabled. Real authenticated execution is not tested without disposable accounts. |
| U07 | IN PROGRESS | Agent Monitor now selects an exact configured ACP instance, creates a durable v2 session, submits prompts, displays streamed events and cancels exact sessions; Connectivity reads configured provider state. Existing PR #19 behavior suite is expanded with agent/connectivity navigation. CI runs Chromium/WebKit/Firefox; local screenshot execution is blocked because Python Playwright is not installed. |
| U08 | IN PROGRESS | Existing v1 security gates are preserved; 2.0 provider/process failure injection remains. |
| U09 | NOT STARTED | Release requires all prior gates and explicit owner authorization. |

## Baseline command results

- `cargo fmt --all -- --check`: PASS before implementation.
- Library/server unit tests: PASS, 16 + 21 tests.
- Mock Unix-socket integration tests: PASS with approved elevated permission;
  the default sandbox alone cannot bind their disposable sockets (`EPERM`).
- Frontend typecheck/build: PASS after the ACP/server/UI milestone.
- Managed ACP integration: PASS, `cargo test --locked --test acp_runtime -- --nocapture` (2 tests).
- Current full Rust acceptance after the multi-provider slice: PASS with elevated
  disposable-socket permission — 31 library tests, 21 server tests, 2 ACP
  fixture tests and 7 mock-daemon tests; `cargo clippy --locked --all-targets
  -- -D warnings`: PASS.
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
- `cargo audit --no-fetch --stale`: PASS with one existing allowed unmaintained warning
  (`rustls-pemfile` RUSTSEC-2025-0134; no fixed upgrade available).
- `cargo deny check`: NOT_COMPLETED because the sandbox cannot acquire the global
  advisory cache lock; npm audit is similarly NOT_COMPLETED because the registry is
  unavailable from this environment.
- Focused post-change Rust checks: PASS, 25 library and 21 server tests; Clippy
  PASS. Consolidated Phase 0/1 verification is PASS.

## Current release-gate disposition

The implementation branch is reviewable and test-clean for the Linux baseline,
but it is not a Universal CodexPilot 2.0 release candidate. The native matrix,
PowerShell, and browser workflows are currently queued on GitHub and therefore
are not yet evidence. WSL2 and physical-device evidence, real third-party
authenticated agent sessions, provider credentials/lifecycle acceptance, and
explicit owner release authorization remain open.

## Safety boundaries

No auth file, credential, raw transcript, private path, production service,
native daemon, public tunnel, release, issue state or pull request merge has
been modified. Native mutations remain opt-in and test-only.
