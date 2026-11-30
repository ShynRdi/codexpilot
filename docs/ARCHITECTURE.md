# CodexPilot architecture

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
