# Phase 4G — Engineering Productivity report

## Scope

Phase 4G adds local productivity tools without changing the native Codex daemon, native session storage, authentication, HTTPS, approval policy or telemetry semantics.

## Delivered

- Separate mode-0600 `productivity.sqlite3` with transactional schema migration and bounded tables for prompts, tags, workflows, steps, execution snapshots, checkpoints, pins, favorites, saved filters and recent selections.
- Authenticated Prompt Library with seeded engineering templates, CRUD/duplicate/search, categories/tags/favorites, explicit `{{variable}}` resolution, composer insertion and JSON export.
- Authenticated manual Workflow Builder with built-in feature, bug, security, review, testing, release, research and documentation workflows. Execution snapshots and status transitions survive service restarts; no automatic native submission or retry is performed.
- Read-only GitHub Center using verified workspace Git metadata. It reports repository identity, branch and read-only status; PR/CI details require an authorized local GitHub CLI and are not fabricated when unavailable.
- More navigation, pinned session/favorite workspace shortcuts, bounded productivity search and an explicit agent-protocol limitation surface.

## Evidence

- Rust: 33 tests pass on an unrestricted runner (16 library, 10 server including productivity, 7 mock-daemon integration; acceptance binaries contain no tests).
- TypeScript: `./node_modules/.bin/tsc --noEmit` PASS.
- Frontend production build: Vite PASS.
- Clippy with warnings denied: PASS.
- Existing mock Unix-socket regression suite: PASS.
- Existing responsive fixture remains available; the build host has Chromium tooling but no WebKit runner and no physical iPhone in the automated environment.

## Safety and limitations

Productivity content is not telemetry and does not contain raw conversations or credentials. Prompt selection never submits a task. Workflow states are local intent and do not claim exactly-once execution across an uncertain native boundary. GitHub integration is read-only and fail-closed without a verified GitHub origin. Codex 0.173.0 does not expose a stable agent identity hierarchy through the allow-listed events, so agent relationships and per-agent metrics are unavailable. Real authorized GitHub acceptance and physical iPhone acceptance remain operator gates.

## Deployment

The release frontend and Rust binary are deployable through the existing CodexPilot service. Native Codex is not restarted and existing device authentication/certificates are preserved. Additional hosting cost: ZERO.

Phase 4G.1 completion details are recorded separately in [PHASE_04G1_REPORT.md](PHASE_04G1_REPORT.md); this original report remains the baseline Phase 4G evidence.
