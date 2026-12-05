# Supported app-server protocol

Validated against the repository's documented WebSocket-over-Unix-socket contract and the installed Codex CLI/app-server 0.173.0. Version-matched generated schemas are checked in under `docs/protocol/codex-0.173.0/`.

## Client requests

| Method | Use | Safety behavior |
|---|---|---|
| `initialize` | Negotiate client identity | Required before `initialized` |
| `initialized` | Complete handshake notification | Sent without an RPC ID |
| `thread/loaded/list` | Discover daemon-loaded IDs | Paginated and validated |
| `thread/list` | Discover stored sessions | State-db-only query, paginated |
| `thread/read` | Read metadata/status | Returned ID must equal requested ID |
| `thread/turns/list` | Read paginated history | Cursor repetition and item limits fail closed |
| `thread/resume` | Explicitly resume or attach one exact thread | Local in-flight lock; exact returned ID and loaded-list reconciliation; no implicit turn |
| `thread/start` | Explicitly create a new thread | No approval or sandbox override is injected |
| `thread/archive` | Clean up the harness's exact disposable thread | Used only after acceptance checks complete |
| `thread/compact/start` | Compact one loaded thread | Explicit user action; no retry |
| `thread/settings/update` | Change future-turn model, effort or plan mode | Exact loaded thread; global config is untouched |
| `turn/settings/update` | Change active-turn model or effort | Exact observed active turn only |
| `thread/name/set` | Rename a loaded thread | Exact loaded thread |
| `thread/fork` | Create a loaded-session fork | Exact loaded source; explicit user action |
| `thread/goal/get`, `thread/goal/set`, `thread/goal/clear` | Read or change native goals | Exact loaded thread; clear requires confirmation |
| `review/start` | Run an inline review | Allow-listed target kinds only |
| `thread/unsubscribe` | Remove this client’s subscription | Observer operation; it does not terminate the native thread |
| `fs/readDirectory`, `fs/readFile`, `fs/getMetadata` | Read workspace metadata/content | Derived from exact thread cwd; traversal, symlinks and sensitive names rejected |
| `model/list` | Discover model catalog and reasoning options | Read-only |
| `account/usage/read`, `account/rateLimits/read` | Read usage metadata | Read-only; unavailable values are not estimated |
| `thread/tokenUsage/updated` | Observe per-thread/per-turn token usage | Version 0.173.0 uses top-level `params.threadId` and `params.turnId`; ingestion keeps one coherent `last` snapshot per exact account/thread/turn identity, retains cache-write/cached/reasoning fields without adding overlapping categories, and marks counter regressions incomplete |
| `skills/list`, `mcpServerStatus/list` | Read native workspace integrations | Read-only |
| `turn/start` | Submit a prompt to an idle loaded thread | Prompt and returned turn ID validated |
| `turn/steer` | Add input to an active turn | Requires exact observed turn ID and sends `expectedTurnId` |
| `turn/interrupt` | Interrupt an active turn | Requires exact observed turn ID and sends `turnId` |

## Server messages

Notifications and server requests are broadcast as JSON values. Events are filtered by exact `threadId`, nested thread ID, or nested turn thread ID before the attach CLI displays them. Global disconnect events are always delivered. Recognized command/file approval requests are retained on their originating WebSocket connection and may be answered once with the exact native request ID, thread ID and turn ID. Permission requests are display-only. Unknown or other-client requests are never answered.

Important lifecycle notifications include `thread/status/changed`, `turn/started`, `turn/completed`, `item/agentMessage/delta`, token-usage notifications, and other app-server events. In the 0.173.0 schema, turn lifecycle payloads carry `params.threadId` and a nested `params.turn.id`; token usage carries top-level `params.threadId` and `params.turnId`. Unknown notification methods are preserved rather than discarded.

## Error and compatibility policy

RPC error envelopes become client errors. Malformed JSON-RPC messages, non-object messages, invalid response IDs, duplicate result/error envelopes, unsupported binary frames, and transport failures terminate the connection and fail pending requests. A timeout means the mutation outcome is unknown; callers must reconcile state before deciding what to do.

The client does not implement global configuration, raw daemon control, queue management, delete, experimental APIs or arbitrary shell execution. Resume is explicit only; if the daemon keeps a thread globally loaded after unsubscribe, this is recorded as attachment rather than used as proof of unloaded-session ownership. Archive is exposed only as the existing explicit exact-thread operation. See `docs/PHASE_04_REPORT.md` for the complete version-matched command matrix.

The browser-only task queue is not a daemon protocol feature. It stores draft prompts locally per exact thread and sends a task only after an explicit user action while the thread is observed loaded and idle; an uncertain response marks the item failed and never retries it.

## Authenticated PWA boundary

The Rust service serves `web/dist` and exposes only these operations under `/api` (except health and pairing):

- `GET /healthz` — process health only; no session data. It includes the non-sensitive `applicationVersion` and installation `releaseId` so a local installer can verify that the expected candidate is the process serving the endpoint.
- `GET /api/auth/state`, `POST /api/auth/pair`, `POST /api/auth/revoke` — one-device pairing and revocation.
- `GET /api/capabilities`, `GET /api/models`, `GET /api/usage`, `GET /api/skills`, `GET /api/mcp` — allow-listed native capability metadata.
- `GET /api/telemetry?from=UNIX&to=UNIX` — authenticated native usage/rate-limit refresh plus local metadata-only analytics; range is bounded to one year.
- `GET /api/sessions`, `GET /api/sessions/:thread`, `GET /api/sessions/:thread/history` — discovery, status and read-only history.
- `POST /api/sessions`, `POST /api/sessions/:thread/attach`, `POST /api/sessions/:thread/resume`, `POST /api/sessions/:thread/archive` — explicit lifecycle actions.
- `GET /api/approvals`, `GET /api/sessions/:thread/approvals`, `POST /api/sessions/:thread/approvals/respond` — centralized and per-thread same-connection native command/file approval cards and one-shot decisions. The global view is display/navigation only; responses remain bound to the owning thread connection.
- `GET /api/sessions/:thread/files`, `GET /api/sessions/:thread/file`, `GET /api/sessions/:thread/changes` — bounded workspace inspection and read-only Git status/diff.
- `POST /api/sessions/:thread/compact`, `/name`, `/fork`, `/settings`, `/goal`, `/review` — typed native controls; all mutations are explicit and exact-thread bound.
- `POST /api/sessions/:thread/turns/:turn/settings` — typed exact-active-turn settings.
- `POST /api/sessions/:thread/turns`, `POST /api/sessions/:thread/turns/:turn/steer`, `POST /api/sessions/:thread/turns/:turn/interrupt` — exact-thread/task controls.
- `GET /api/events/:thread` — authenticated WebSocket filtered to the exact thread ID.
- `GET/POST/PUT/DELETE /api/productivity/prompts...` — local prompt library CRUD, duplication, usage timestamps and explicit client-side variable insertion; no native RPC is implied.
- `GET/POST/PUT /api/productivity/workflows...` and `GET/PUT /api/productivity/executions...` — local workflow templates and manual checkpoint state. `POST /api/productivity/executions/:id/steps/:step/execute` claims one ready step, submits one exact-thread native turn and persists the returned exact turn ID; `PUT /api/productivity/executions/:id/steps/:step` is an explicit operator checkpoint update. These routes never retry a native turn.
- `GET/PUT/DELETE /api/productivity/preferences/:kind/:value` — local pins and workspace favorites; `GET /api/productivity/search` is bounded local productivity search.
- `GET /api/productivity/github?thread=...` — verified workspace GitHub remote, read-only Git metadata and bounded pull request, CI, issue and release metadata from fixed local `gh` commands; it is unavailable for non-GitHub remotes and never exposes arbitrary CLI control. `GET /api/productivity/agents?thread=...` reads only exact-thread metadata and sanitized native subagent event shapes; controls remain disabled until ownership is verified.
- `GET /api/auth/devices`, `PUT/DELETE /api/auth/devices/:id`, `POST /api/auth/devices/revoke-others`, `POST /api/auth/devices/revoke-all` — authenticated independent device records and revocation; responses contain no credentials.
- `POST /api/auth/pairing` and `POST /api/auth/pair` — authenticated creation and public one-time consumption of short-lived additional-device pairing codes. Legacy pairing migration preserves the existing cookie and stores only a token verifier.
- `GET /api/auth/security-events` — bounded metadata-only trust activity. `POST/DELETE /api/auth/push` registers or removes an authenticated device's allow-listed browser push subscription with validated browser keys.
- `GET /api/auth/push/status` — returns only the public VAPID key, sender readiness, current-device subscription state, preferences and sanitized delivery outcome.
- `GET/PUT /api/auth/push/preferences` — reads or updates current-device notification categories and the global enable switch.
- `POST /api/auth/push/test` — explicit current-device generic test delivery; it is never sent automatically.
- `GET/PUT /api/host` — persistent host identity and display name. Host switching is direct browser navigation to a user-managed HTTPS origin; no server-side proxy or cross-host credential sharing is provided.

Browser mutations require an allowed same-origin `Origin` when one is present. API and WebSocket authentication use a mode-0600 pairing token via an HttpOnly SameSite cookie or explicit bearer header. No private API response is cached by the service worker. The HTTP boundary adds no mutation retries; a timeout or disconnect remains uncertain and requires fresh status/history reconciliation. Temporary image files are mode 0600 under a mode 0700 process-owned directory and are removed on terminal turn events or service drop.
