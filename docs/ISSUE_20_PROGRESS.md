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
- Phase 00 artifacts were persisted in the repository: this ledger, the master
  roadmap section, platform/agent/connection/design/acceptance matrices, and
  the architecture extension.

## Evidence ledger

| Phase | Status | Evidence / limitation |
| --- | --- | --- |
| U00 | PASS | Repository and GitHub audit recorded above; architecture artifacts present. |
| U01 | IN PROGRESS | Existing Linux Unix-socket transport is verified. Cross-platform transport/path abstraction is next; native macOS/Windows/WSL runners are not available in this workspace. |
| U02 | IN PROGRESS | Existing checksum-safe POSIX installer is preserved. PowerShell installer and cross-platform lifecycle tests are next. |
| U03 | IN PROGRESS | Existing loopback, trusted HTTPS, pairing, revocation and WebSocket origin gates are preserved. Provider registry is next; no public provider login/exposure will be automated. |
| U04 | IN PROGRESS | Existing exact Codex thread identity/routing is preserved. Provider-neutral capability model is next. |
| U05 | NOT STARTED | No ACP claim until negotiated, bounded protocol tests exist. |
| U06 | BLOCKED/PENDING | Additional agent accounts, binaries, protocol terms and native runners are prerequisites. |
| U07 | IN PROGRESS | PR #19 Chromium fixture is preserved. WebKit/Firefox/physical device screenshot evidence remains separate. |
| U08 | IN PROGRESS | Existing v1 security gates are preserved; 2.0 provider/process failure injection remains. |
| U09 | NOT STARTED | Release requires all prior gates and explicit owner authorization. |

## Baseline command results

- `cargo fmt --all -- --check`: PASS before implementation.
- Library/server unit tests: PASS, 16 + 21 tests.
- Mock Unix-socket integration tests: NOT PASS in the default sandbox because
  socket bind returned `Operation not permitted`; rerun with approved elevated
  test permission is required and must remain disposable.
- Frontend typecheck/build did not run in the chained baseline command after the
  socket-test failure; it is a required next gate.

## Safety boundaries

No auth file, credential, raw transcript, private path, production service,
native daemon, public tunnel, release, issue state or pull request merge has
been modified. Native mutations remain opt-in and test-only.
