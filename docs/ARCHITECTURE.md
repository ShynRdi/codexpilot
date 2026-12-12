# CodexPilot architecture

## Web application boundary

The PWA is one process layered over the existing `Client`. The single daemon actor remains the only owner of the Unix-socket WebSocket and request-correlation state. Axum handlers submit read-only snapshots and explicit mutations into that client, while a bounded broadcast fanout filters native events by exact thread ID for each browser WebSocket. The frontend has no daemon socket access and no shell endpoint.

The compiled Vite output is served by the same Rust process. Static service-worker caching is limited to shell assets; `/api` and WebSocket traffic are never cached. The default bind is loopback. A private bind or direct TLS certificate is configured explicitly through CLI flags/environment, and an external trusted reverse proxy can terminate HTTPS in front of the loopback service.

Pairing is intentionally small and file-backed: a mode-0600 configuration stores one random device token and a one-time pairing code. Authenticated requests use an HttpOnly SameSite cookie or explicit bearer token; browser mutations check same-origin `Origin`, pairing attempts are rate-limited, and revocation rotates the token/code. This is single-user direct access, not a multi-host authorization system.

## Scope

CodexPilot is a local Rust client for an already-running Codex app-server daemon. It is not a daemon manager, terminal emulator, subprocess supervisor, HTTP server, or replacement agent runtime.

## Connection model

`Client::connect` opens the existing Unix socket and performs the documented WebSocket handshake, then sends `initialize` and `initialized`. One Tokio task owns the WebSocket. All callers submit requests through a bounded command channel; this prevents concurrent writers from interleaving frames while allowing concurrent callers.

The task assigns monotonically increasing numeric JSON-RPC IDs, keeps pending replies by ID, and independently broadcasts notifications and server requests. Responses are delivered only to the exact pending ID. A response with an unknown ID is surfaced as `pilot/unmatched-response`; it is never delivered to another request.

The actor responds to WebSocket pings, recognizes close/error/EOF, bounds pending cleanup, and resolves pending requests with an uncertain-outcome error on disconnect. It never retries a request. `Client::disconnect` sends a bounded WebSocket close; dropping the last client also closes the transport.

## Session model

Session discovery combines the loaded-daemon list with state-db-backed stored sessions. The two loaded snapshots are taken around the stored list, so a change is reported through `snapshotMayRace`. Exact thread IDs remain the identity key. Rows are grouped only by their exact `cwd`; missing or empty cwd is displayed as `(unknown workspace)`, and metadata from the server is retained.

`thread/resume` is permitted only after the exact ID is present in `thread/loaded/list`. There is no offline resume fallback. This intentionally fails closed for unloaded sessions because this client cannot establish rollout ownership or concurrent-writer safety from the current documented local protocol.

## Task model

`thread/start` is an explicit new-session operation. `turn/start` requires a loaded, idle thread and a valid turn ID in its response. The client records active turn IDs from `turn/started`, `turn/completed`, and idle status notifications. Steering and interruption require the exact currently observed thread and turn IDs; if no active turn has been observed, the action is refused. The app-server remains the final authority through `expectedTurnId` and `turnId`.

All approval and sandbox policy decisions stay in Codex. Server requests, including approval requests, are displayed as unhandled events and are never answered automatically.

## Universal 2.0 seams

Issue #20 extends this architecture through explicit seams rather than by
loosening the verified Codex boundary:

- `platform` owns application directories, local endpoint selection and service
  manager metadata. It is read-only discovery unless an operator explicitly
  invokes a lifecycle action.
- `transport` owns the local byte stream used by the JSON-RPC client. Unix
  sockets remain the verified Linux implementation; Windows named pipes are a
  target-specific implementation and require native runner evidence before a
  support claim.
- `agent` owns provider, instance, session identity and capability metadata.
  Provider identity is always carried alongside native session identity, so two
  agents cannot share a session or approval namespace accidentally.
- `connection` owns read-only provider detection and endpoint health metadata.
  Provider login, public exposure, tunnel lifecycle and repair are explicit
  consent-gated operations; no generic proxy or automatic third-party login is
  introduced.

The provider-neutral types are descriptive until an adapter has passed its own
protocol, security and native-agent gates. Existing Codex routes continue to
use exact thread/turn/connection checks and are not rewritten through a generic
fallback.
