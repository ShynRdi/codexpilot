# Release candidate acceptance

This document records the isolated Sprint 04A acceptance run for PR #21. It
does not authorize merge, publication, deployment, or public exposure.

## Candidate and harness

- Branch: `feature/issue-20-universal-codexpilot`
- Source commit at the committed-source run: `c99648a`
- Harness: `scripts/release-candidate-acceptance.sh`
- Exact command:

  ```sh
  CODEXPILOT_ACCEPTANCE_REPORT_DIR=/tmp/codexpilot-release-acceptance-c99648a \
    scripts/release-candidate-acceptance.sh
  ```

- Report: `/tmp/codexpilot-release-acceptance-c99648a/summary.md`
- Isolation: temporary configuration and synthetic fixtures; no production
  configuration, credentials, native daemon, workspace, tunnel, or account was
  used.

## Executed results

| Gate | Result | Evidence |
| --- | --- | --- |
| Rust format | PASS | `rust_fmt.log` |
| Rust check | PASS | `rust_check.log` |
| Clippy with warnings denied | PASS | `rust_clippy.log` |
| Rust library/binary tests | PASS | 41 library tests, 21 binary tests |
| ACP and Windows transport targets | PASS | 2 ACP tests; Windows transport has 0 Linux cases |
| Packaged backend | PASS | 1 packaged HTTP/WebSocket acceptance test |
| Frontend typecheck/build | PASS | `tsc --noEmit`, Vite production build |
| Responsive fixture | PASS | 11 viewport states |
| Push fixture | PASS | 11 scenarios |
| Service Worker fixture | PASS | Chromium lifecycle fixture |
| Agent manifest mapping | PASS | All nine ACP launch mappings |
| Connectivity ownership/provider tests | PASS | 5 focused tests |
| `cargo audit --no-fetch --stale` | PASS | One existing allowed unmaintained warning |
| `cargo deny check` | PASS | advisories, bans, licenses, sources |

## UI evidence

The final built frontend was tested with deterministic API/WebSocket fixtures.
Screenshots are evidence, not automatically approved golden changes.

| Set | Result | Location |
| --- | --- | --- |
| Dark Chromium + Firefox | 80/80 PASS across mobile, keyboard-like, landscape, tablet and desktop | `/tmp/codexpilot-ui-rc-dark/report.json` |
| Light Chromium + Firefox | 30/30 PASS across mobile, tablet and desktop | `/tmp/codexpilot-ui-rc-light/report.json` |
| WebKit startup | BLOCKED: missing `libwoff2dec.so.1.0.2` | `/tmp/codexpilot-ui-rc-webkit/report.json` |

Representative inspected screenshots:

- `/tmp/codexpilot-ui-rc-dark/chromium-desktop-agent-connectivity.png`
- `/tmp/codexpilot-ui-rc-dark/chromium-iphone-390-unified-rendering-permissions.png`
- `/tmp/codexpilot-ui-rc-light/firefox-desktop-unified-new-session.png`

The inspected screens showed the charcoal/lavender Connectivity surface,
chronological ACP messages with Markdown/table/code rendering, and the light
theme conversation composer with no visible global overflow.

## Issue #20 audit

| Requirement area | Disposition | Evidence / remaining gate |
| --- | --- | --- |
| CI and native runners | Existing implementation preserved | Final hosted workflows intentionally not polled; native execution remains a hosted gate |
| Server without Codex | PASS | Packaged backend starts and serves ACP fixture without Codex |
| Managed ACP runtime | PASS in fixture layer | ACP initialize/session/prompt/permission/cancel lifecycle tests pass |
| Provider manifests | PASS | `resources/agents/*.json`, fixed arguments, manifest unit tests |
| Capability negotiation | PASS in fixture layer | Unprobed providers advertise no guessed controls |
| Durable universal sessions/events | PASS in existing acceptance | Existing universal store, snapshot, replay and permission tests preserved |
| Unified UI | PASS in Chromium/Firefox fixture layer | 110 focused final scenarios pass; WebKit host dependency blocked |
| Pairing and QR | Existing implementation preserved | Real second-device decode/confirmation remains operator evidence |
| Connectivity config safety | PASS | Versioned atomic config, scoped Tailscale removal, consent gate |
| Cloudflare cross-process ownership | PASS in disposable Unix fixture | Owner token + process creation identity + executable fingerprint; real Cloudflare account not used |
| Real agents | NOT_TESTED | Requires operator-installed executables and upstream authentication |
| Real external connectivity | NOT_TESTED | Requires operator-authorized provider account/domain/network |
| Release/publication | NOT_AUTHORIZED | No merge, release, deploy, or public endpoint performed |

## Remaining blockers

- Native Windows x86_64/ARM64 and macOS execution evidence must come from their
  native runners or hosts.
- WebKit requires the host dependency `libwoff2dec.so.1.0.2` or supported CI
  evidence.
- Real ACP handshakes/sessions require operator-installed agents and
  provider-owned authentication.
- Real Tailscale and Cloudflare lifecycle acceptance requires explicit local
  authorization and disposable provider resources.
- Physical-device PWA, QR decode, push, safe-area and keyboard evidence remains
  operator-owned.
