# Phase 4I security audit

Audit scope: the authenticated direct-access service, browser PWA, local
SQLite stores, native app-server boundary, Git/GitHub read-only adapters, and
the Web Push sender. Review used source inspection, existing focused tests,
mock Unix-socket tests, browser fixtures, real Chromium Service Worker
lifecycle tests, and the already recorded Codex 0.173.0 acceptance evidence.
This is not a penetration test.

## Findings fixed on this branch

### High — cross-origin authenticated WebSocket was accepted

- Component: `src/server.rs` `events_ws`.
- Root cause: the handshake checked the cookie/token but did not apply the
  existing same-origin `Origin` policy used by HTTP mutations.
- Preconditions: a victim browser had a valid cookie and an attacker could
  cause it to open a WebSocket to the private CodexPilot origin.
- Impact: cross-site WebSocket reads could expose session events and approval
  metadata.
- Remediation: reject a disallowed `Origin` before upgrading the socket.
- Regression: `websocket_origin_check_rejects_cross_site_cookie_access` plus the
  existing origin and authenticated WebSocket boundary checks.
- Verification: Rust server suite passes; no browser API is exposed to a
  foreign origin by the application CSP.

### Medium — valid large image turns were blocked by the extractor limit

- Component: `src/server.rs` turn route.
- Root cause: the frontend/documented attachment limit permits three images up
  to 6 MiB, while the default JSON body limit could reject a base64-encoded
  request before content validation.
- Impact: supported attachment behavior was inconsistent and could encourage
  unsafe workarounds.
- Remediation: apply a 32 MiB limit only to the turn-input route; decoded
  attachment count, media type, content signature and per-file limits remain
  enforced by `AttachmentStore`.
- Regression: existing image validation tests and the browser attachment
  interaction fixture remain green.

## Reviewed controls

- Authentication uses random device tokens, stores SHA-256 verifiers, keeps the
  browser token in an HttpOnly SameSite cookie, and checks revocation for HTTP
  and live WebSocket access.
- Pairing is short-lived, single-use, attempt-limited and rate-limited under a
  serialized configuration lock. Pairing codes are only returned to an
  authenticated device for additional pairing; the initial code is printed by
  the local service for the local operator. The service journal must therefore
  remain user-private; no code is committed or returned by device APIs.
- HTTP mutation origin checks and the Phase 4I WebSocket origin check preserve
  same-origin browser boundaries. Caddy remains the only configured external
  listener.
- Native approvals retain exact request/thread/turn identity and connection
  ownership. Permission and other-client requests remain display-only.
- Native mutations are not automatically retried after timeout/disconnect.
- Workspace browsing rejects absolute paths, traversal, symlinks, sensitive
  names, non-regular files and oversized previews. Git uses fixed arguments,
  isolated configuration, no external diff/text conversion, bounded output and
  a timeout.
- Attachments are content-validated, size-bounded, stored under a mode-0700
  temporary directory with mode-0600 files, and cleaned after terminal events
  or disconnect.
- CSP, `nosniff`, frame denial, no-referrer, secure cookie configuration and
  service-worker API no-store behavior are present. Markdown uses the existing
  renderer without raw HTML enabling.
- Telemetry/productivity databases are separate, parameterized, mode-0600
  stores and exclude raw prompts, responses, credentials and file contents.
- Web Push uses maintained VAPID/encryption code, strict endpoint allow-listing,
  DNS private-address rejection, redirect denial, TLS verification, bounded
  time/concurrency, generic payloads, device binding and revocation cleanup.

## Severity and residual risk

No unresolved verified critical or high-severity defect was found in the
supported direct-access feature set during this audit. Residual risks are:

- A same-user process that can access the Unix socket or user service state can
  impersonate the local operator; this is an operating-system trust boundary.
- The local pairing code is intentionally available to the local operator via
  the service journal during first pairing. Operators must protect journal
  access and never copy the code into tickets or screenshots.
- Unloaded-session ownership and other-client approvals are intentionally
  fail-closed because Codex 0.173.0 does not provide sufficient guarantees.
- Push submission is not proof of physical notification display. iOS/WebKit
  background behavior remains an operator/platform evidence boundary.

## Supply-chain and privacy preflight

Tracked-file inspection found no committed credentials, pairing codes, VAPID
private keys, CA keys, auth databases, raw transcripts or debug dumps. Private
deployment state remains outside Git. `Cargo.lock` and `web/package-lock.json`
are committed. Advisory database availability is recorded in the Phase 4I
report; no blind dependency upgrade was performed.

The direct dependency inventory is: Rust `anyhow`, `axum`, `axum-server`,
`base64`, `clap`, `futures-util`, `getrandom`, `jwt-simple`, `rand`, `reqwest`,
`rusqlite`, `serde`, `serde_json`, `sha2`, `tokio`, `tokio-tungstenite`,
`tower-http`, `url` and `web-push`; frontend React/React DOM, Lucide, React
Markdown, remark-gfm, and the Vite/TypeScript/Tailwind/PostCSS build tools.
Exact transitive versions are lockfile-controlled. License metadata was not
invented where manifests do not declare it; a full license-policy gate requires
`cargo-deny` or equivalent to be installed and is therefore recorded as
unavailable rather than claimed PASS.
