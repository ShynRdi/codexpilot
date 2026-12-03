# Phase 4 native capability audit

Audit date: 2026-12-04. The installed managed Codex CLI and app-server both report `0.173.0`. The matching official source is the `rust-v0.173.0` tag. Version-matched generated schemas are in `docs/protocol/codex-0.173.0/`.

References: [Codex app-server](https://github.com/openai/codex/tree/rust-v0.173.0/codex-rs/app-server) and the [version-matched native slash-command registry](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/tui/src/slash_command.rs).

## Compatibility matrix

The installed native registry contains these commands. “Native” means CodexPilot invokes the documented RPC listed below; “client” means it is a local UI operation; “deferred” means it is visible in the audit but not exposed as a mutation.

| Native command(s) | Classification | CodexPilot operation or reason |
|---|---|---|
| `/model` | Native | `model/list`, `thread/settings/update` (future turns) |
| `/status`, `/usage` | Native | `thread/read`, `account/usage/read`, `account/rateLimits/read` |
| `/compact` | Native | `thread/compact/start` |
| `/new` | Native | `thread/start` |
| `/rename` | Native | `thread/name/set` |
| `/fork` | Native | `thread/fork`, loaded exact source only |
| `/plan` | Native | `thread/settings/update` with version-matched collaboration mode |
| `/goal` | Native | `thread/goal/get/set/clear` |
| `/review` | Native | `review/start` with allow-listed targets |
| `/diff` | Client-side verified integration | `GET /sessions/:thread/changes`, fixed bounded Git status/diff, exact native workspace |
| `/skills` | Native read-only | `skills/list` |
| `/mcp` | Native read-only | `mcpServerStatus/list` |
| `/permissions` | Client/read-only | policy is displayed; policy changes remain native TUI-only |
| `/help` | Client | command palette and capability metadata |
| `/archive` | Existing native | `thread/archive`, explicit confirmation |
| `/resume` | Native, explicit | `thread/resume`; exact returned ID, local in-flight lock, no implicit turn; unloaded ownership remains unproven |
| `/approve` | Client-side native routing | Same-connection command/file approval cards; exact request/thread/turn, one response; permissions/other-client requests display-only |
| `/permissions` mutation | Unsafe | Native policy remains owned by Codex; Pilot exposes metadata only |
| `/init` | Deferred | Workspace-writing integration is not exposed |
| `/mention` | Client-side verified integration | Workspace-safe `fs/readDirectory`/`fs/readFile`; references remain explicit client input |
| `/config`, `/daemon`, `/logout`, `/rc` | Unsafe/deferred | no global configuration, daemon control or remote-control surface |
| `/presets`, `/daybreak`, `/ide`, `/keymap`, `/vim`, `/setup-default-sandbox`, `/experimental`, `/memories`, `/hooks`, `/import`, `/delete`, `/worktree`, `/app`, `/config`, `/recap`, `/voice`, `/agents`, `/side`, `/btw`, `/copy`, `/export`, `/raw`, `/tui`, `/clear`, `/warnings`, `/cd`, `/pwd`, `/debug-config`, `/title`, `/statusline`, `/theme`, `/pets`, `/plugins`, `/feedback`, `/rollout`, `/ps`, `/stop`, `/test-approval`, `/subagents`, `/debug-m-drop`, `/debug-m-update` | Deferred or unsafe | no verified safe web mapping in this sprint; no command is blindly sent to the model |

The exact full native enum, aliases and availability rules remain in the generated `ClientRequest.json` plus the official source. CodexPilot’s runtime registry is intentionally smaller than the native registry: only operations with an explicit safety boundary are actions in the web UI.

## Delivered

- Typed backend wrappers and an authenticated `/api/capabilities` registry.
- Slash command palette with search, category grouping, touch support and availability explanations.
- Native model catalog and future-turn reasoning/model settings.
- Native status/usage, compaction, plan mode, goals, rename, fork and review actions.
- Read-only skills, MCP, permission and usage panels.
- Exact loaded-thread validation for all exposed mutations; active-turn settings require the exact observed turn.
- Service-worker shell cache bumped; private API data remains `no-store` and is not cached.

## Safety and limitations

The web client answers only same-connection command/file approvals with a native-offered choice. It does not answer permission requests or requests owned by another client, does not claim unloaded-session ownership, does not alter global config, and does not retry uncertain mutations. A daemon disconnect fails pending calls and clears approval state; the UI reconnects only read/reconciliation paths. Real mutating verification uses a disposable Codex session; no real project session was used.

## Phase 4B evidence

Installed CLI and app-server: `0.173.0`. The disposable real-daemon harness created and discovered a fresh thread, exercised native model discovery, name and goal operations, completed a harmless turn, compacted it, verified exact `thread/resume` attachment after `thread/unsubscribe` left the daemon’s global loaded list unchanged, submitted a native `localImage` input, and observed a real approval request answered with the daemon-offered `cancel` choice. The harness printed only aggregate results: `phase4b_resume=LOADED_ATTACHMENT_PASS`, `phase4b_approval=CANCEL_PASS`, `phase4b_native=PASS`.

The harness did not certify unloaded-session ownership because the installed daemon kept the disposable thread globally loaded after unsubscribe. That scenario remains blocked until the native daemon exposes a daemon-wide ownership/concurrency guarantee. Background push notifications remain deferred because an iOS PWA may be suspended. Physical iPhone behavior remains an operator gate.
