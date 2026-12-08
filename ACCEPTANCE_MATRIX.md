# Universal CodexPilot 2.0 acceptance matrix

| Gate | Evidence source | Current status |
| --- | --- | --- |
| U00 repository and PR audit | Issue #20, Git refs, GitHub API metadata | PASS: PR #19 open/draft/unmerged; current head is `fe4b9ca`; main is v1.0.2 |
| Existing Rust behavior | `scripts/verify-phase01.sh` | PASS: 25 library, 21 server, 7 mock-daemon socket tests; Clippy, release build and diff checks |
| Existing frontend | TypeScript, Vite build, push/responsive/service-worker fixtures | PASS: 11 push scenarios, 11/11 Chromium responsive states, service-worker lifecycle |
| Linux native Codex | `docs/PHASE_01_REPORT.md`, `docs/OPERATOR_ACCEPTANCE.md` | PASS for documented Debian 13 baseline |
| Cross-platform runtime | Native target runners, not cross-compile alone | NOT_TESTED beyond current Linux evidence |
| Installer lifecycle | `scripts/test-installer*.sh`, target OS runners | Linux baseline PASS; Windows/macOS pending |
| Connection providers | Provider-specific detect/config/health/recovery evidence | Loopback + operator-managed HTTPS PASS; integrations pending |
| Agent integrations | Per-provider protocol and capability tests | Codex PASS; all additional agents pending or blocked |
| UI/UX and accessibility | Responsive fixture, WebKit/Firefox, screenshots, physical devices | Chromium baseline PASS; other evidence pending |
| Security/reliability | Unit, integration, failure injection, dependency audit | Existing v1 gates PASS; 2.0 expansion pending |
| Release | Maintainer review and explicit authorization | Not authorized; no automatic publication |

Every row must retain the layer (mock, built frontend, packaged backend, native
agent, physical device, or external network), exact command, version, commit and
artifact fingerprint. Missing prerequisites remain blockers rather than inferred
successes.
