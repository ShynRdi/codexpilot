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
| U01 | IN PROGRESS | `platform` and `transport` modules now centralize application paths, endpoint override, service-manager metadata and Unix/named-pipe target seams. Linux compiles/tests; native macOS/Windows/WSL runners are not available here. |
| U02 | IN PROGRESS | Existing checksum-safe POSIX installer is preserved. `scripts/install.ps1` now performs local ZIP checksum verification and staged rollback-safe replacement; PowerShell execution and service lifecycle remain untested. |
| U03 | IN PROGRESS | Existing loopback, trusted HTTPS, pairing, revocation and WebSocket origin gates are preserved. Authenticated `/api/connections` exposes a read-only provider registry; no public provider login/exposure is automated. |
| U04 | IN PROGRESS | Existing exact Codex thread identity/routing is preserved. Authenticated `/api/agents` now exposes provider, instance and capability metadata with explicit unsupported controls; additional adapters are not claimed. |
| U05 | IN PROGRESS | Existing JSON-RPC transport now uses a 4 MiB bounded frame encoder/parser, method-size validation and exact protocol negotiation helpers with unit tests. No additional-agent ACP support is claimed until a compatible native agent is tested. |
| U06 | IN PROGRESS / BLOCKED | `/api/agents` now catalogs Codex as VERIFIED, custom ACP as EXPERIMENTAL, additional named integrations as UNSUPPORTED, and Aider as BLOCKED. Additional agent binaries, accounts, protocol terms and native runners remain prerequisites for real adapters. |
| U07 | IN PROGRESS | PR #19 Chromium fixture is preserved. WebKit/Firefox/physical device screenshot evidence remains separate. |
| U08 | IN PROGRESS | Existing v1 security gates are preserved; 2.0 provider/process failure injection remains. |
| U09 | NOT STARTED | Release requires all prior gates and explicit owner authorization. |

## Baseline command results

- `cargo fmt --all -- --check`: PASS before implementation.
- Library/server unit tests: PASS, 16 + 21 tests.
- Mock Unix-socket integration tests: PASS with approved elevated permission;
  the default sandbox alone cannot bind their disposable sockets (`EPERM`).
- Frontend typecheck/build: PASS after the first implementation milestone.
- Focused post-change Rust checks: PASS, 25 library and 21 server tests; Clippy
  PASS. Consolidated Phase 0/1 verification is PASS.

## Current release-gate disposition

The implementation branch is reviewable and test-clean for the Linux baseline,
but it is not a Universal CodexPilot 2.0 release candidate. Native macOS,
Windows, WSL2 and ARM64 runners; PowerShell execution; real third-party agent
adapters; provider-specific connection lifecycle tests; WebKit/Firefox and
physical device evidence; and explicit owner release authorization remain open.

## Safety boundaries

No auth file, credential, raw transcript, private path, production service,
native daemon, public tunnel, release, issue state or pull request merge has
been modified. Native mutations remain opt-in and test-only.
