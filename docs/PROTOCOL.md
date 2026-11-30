# Supported app-server protocol

Validated against the repository's documented WebSocket-over-Unix-socket contract and targeted at Codex CLI/app-server 0.172.0.

## Client requests

| Method | Use | Safety behavior |
|---|---|---|
| `initialize` | Negotiate client identity | Required before `initialized` |
| `initialized` | Complete handshake notification | Sent without an RPC ID |
| `thread/loaded/list` | Discover daemon-loaded IDs | Paginated and validated |
| `thread/list` | Discover stored sessions | State-db-only query, paginated |
| `thread/read` | Read metadata/status | Returned ID must equal requested ID |
| `thread/turns/list` | Read paginated history | Cursor repetition and item limits fail closed |
| `thread/resume` | Attach to an already-loaded thread | Preflight loaded-ID check; no offline fallback |
| `thread/start` | Explicitly create a new thread | No approval or sandbox override is injected |
| `thread/archive` | Clean up the harness's exact disposable thread | Used only after acceptance checks complete |
| `turn/start` | Submit a prompt to an idle loaded thread | Prompt and returned turn ID validated |
| `turn/steer` | Add input to an active turn | Requires exact observed turn ID and sends `expectedTurnId` |
| `turn/interrupt` | Interrupt an active turn | Requires exact observed turn ID and sends `turnId` |

## Server messages

Notifications and server requests are broadcast as JSON values. Events are filtered by exact `threadId`, nested thread ID, or nested turn thread ID before the attach CLI displays them. Global disconnect events are always delivered. A server request with an ID is intentionally not answered; this preserves native approval routing and avoids automatic approval.

Important lifecycle notifications include `thread/status/changed`, `turn/started`, `turn/completed`, `item/agentMessage/delta`, token-usage notifications, and other app-server events. Unknown notification methods are preserved rather than discarded.

## Error and compatibility policy

RPC error envelopes become client errors. Malformed JSON-RPC messages, non-object messages, invalid response IDs, duplicate result/error envelopes, unsupported binary frames, and transport failures terminate the connection and fail pending requests. A timeout means the mutation outcome is unknown; callers must reconcile state before deciding what to do.

The client does not implement methods for approvals, remote control, queue management, archive/delete, experimental APIs, or offline resume. Those operations remain unsupported rather than being approximated through private state or local database writes.
