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
| Agent integrations | Versioned manifests, fixed launch mapping, executable ACP fixture, negotiated capabilities | Codex PASS; all nine ACP manifests validated; deterministic launch mapping PASS; real third-party sessions NOT_TESTED |
| UI/UX and accessibility | Responsive fixture, WebKit/Firefox, screenshots, physical devices | Chromium baseline PASS; other evidence pending |
| Security/reliability | Unit, integration, failure injection, dependency audit | Existing v1 gates PASS; 2.0 expansion pending |
| Release | Maintainer review and explicit authorization | Not authorized; no automatic publication |

Every row must retain the layer (mock, built frontend, packaged backend, native
agent, physical device, or external network), exact command, version, commit and
artifact fingerprint. Missing prerequisites remain blockers rather than inferred
successes.

## Sprint 03 evidence

- `cargo test --locked --lib --bins`: 40 library tests and 21 binary tests PASS.
- `cargo fmt --all`: PASS.
- `cargo check --locked` and `cargo clippy --locked --all-targets -- -D warnings`: PASS on Linux.
- `./node_modules/.bin/tsc --noEmit` and `./node_modules/.bin/vite build`: PASS.
- `cargo check --locked --target x86_64-pc-windows-gnu`: NOT_TESTED to completion;
  the target is installed but this host lacks `x86_64-w64-mingw32-gcc`, required
  by existing `ring`/`aws-lc-sys` build scripts.
- Real agent handshakes, authenticated sessions, Tailscale accounts, Cloudflare
  credentials, macOS execution, Windows native execution and physical-device
  UI evidence remain NOT_TESTED here. They are not inferred from manifests.
