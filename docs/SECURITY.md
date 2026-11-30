# Security and safety posture

## Trust boundary

The Unix socket and Codex daemon are local, user-owned resources. CodexPilot now has one optional HTTP(S) listener for the authenticated PWA, but it binds loopback by default, never exposes the raw daemon, and never executes shell commands on behalf of a session. A private-interface bind is an explicit operator configuration choice.

## Approval and sandbox policy

CodexPilot sends no approval response and does not alter approval policy, sandbox mode, permissions, remote-control state, or daemon configuration. Approval requests are surfaced as unhandled server requests so the native TUI or other authorized client remains responsible. Acceptance must never attach to an unrelated approval-pending session.

## Mutation safety

The client never retries mutations automatically. A timeout or disconnect is reported as an uncertain outcome. New-session creation and turn operations are explicit CLI actions. Existing loaded sessions are attached only by exact thread ID. Steering and interruption require the exact active turn ID observed for that thread, preventing stale controls from targeting a later turn.

Unloaded-session resume is intentionally unsupported. Safe offline ownership and concurrent-writer checks are not established by the documented app-server API used here, so the client refuses the operation.

## Data handling

Session output can include prompts, responses, file paths, and approval details. Do not upload or commit unredacted CLI output, daemon logs, session IDs, credentials, `auth.json`, or private workspace paths. Repository acceptance reports contain only aggregate or redacted results.

## Remaining risks

The local Unix socket is still a privileged control surface for the owning user. A malicious same-user process could impersonate or observe a client. The PWA uses a mode-0600 pairing configuration, an HttpOnly SameSite cookie or explicit bearer token, pairing rate limiting, same-origin checks for browser mutations, security response headers, no-store API responses, exact thread/turn validation and device-token revocation. When TLS terminates at the configured Caddy reverse proxy, `CODEXPILOT_SECURE_COOKIES=true` makes the backend emit Secure cookies even though its daemon-facing listener remains HTTP loopback. Service-worker caching is restricted to static shell assets; API responses and conversations are never cached. Direct HTTP on a private address is authenticated but is not trusted HTTPS and must not be represented as complete iPhone PWA acceptance.

Caddy uses a persistent user-scoped storage directory for its locally managed CA and leaf keys. Only the public root certificate may be exported. The CA private key, leaf private key, pairing config and device token remain local and outside Git. Caddy's admin API is disabled, the proxy binds to one configured private interface, and no port-80 redirect listener is intentionally configured.

The pairing code is printed only by the local service process. Do not put it in shell history, screenshots, issue comments or repository files. Cloud relay, Tailscale, public exposure, multi-host authorization and unattended approval routing remain out of scope.
