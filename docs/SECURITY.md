# Security and safety posture

## Trust boundary

The Unix socket and Codex daemon are local, user-owned resources. CodexPilot does not bind a network listener, expose an HTTP API, start or restart the daemon, read the Codex state database directly, scrape terminal output, or execute shell commands on behalf of a session.

## Approval and sandbox policy

CodexPilot sends no approval response and does not alter approval policy, sandbox mode, permissions, remote-control state, or daemon configuration. Approval requests are surfaced as unhandled server requests so the native TUI or other authorized client remains responsible. Acceptance must never attach to an unrelated approval-pending session.

## Mutation safety

The client never retries mutations automatically. A timeout or disconnect is reported as an uncertain outcome. New-session creation and turn operations are explicit CLI actions. Existing loaded sessions are attached only by exact thread ID. Steering and interruption require the exact active turn ID observed for that thread, preventing stale controls from targeting a later turn.

Unloaded-session resume is intentionally unsupported. Safe offline ownership and concurrent-writer checks are not established by the documented app-server API used here, so the client refuses the operation.

## Data handling

Session output can include prompts, responses, file paths, and approval details. Do not upload or commit unredacted CLI output, daemon logs, session IDs, credentials, `auth.json`, or private workspace paths. Repository acceptance reports contain only aggregate or redacted results.

## Remaining risks

The local Unix socket is still a privileged control surface for the owning user. A malicious same-user process could impersonate or observe a client. Remote access, pairing, authentication, authorization, audit logging, and revocation are Phase 3 work and must not be added implicitly during Phase 0/1.
