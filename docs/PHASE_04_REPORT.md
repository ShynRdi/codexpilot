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
| `/diff` | Requires verified integration | Safe workspace-bound read-only changes panel is not exposed yet |
| `/skills` | Native read-only | `skills/list` |
| `/mcp` | Native read-only | `mcpServerStatus/list` |
| `/permissions` | Client/read-only | policy is displayed; policy changes remain native TUI-only |
| `/help` | Client | command palette and capability metadata |
| `/archive` | Existing native | `thread/archive`, explicit confirmation |
| `/resume` | Unsupported | disabled: safe ownership and concurrent-writer guarantees are not established |
| `/approve`, `/permissions` mutation | Unsafe | server requests are never answered by Pilot; native approval routing remains fail-closed |
| `/init`, `/mention` | Deferred | workspace-writing/file-reference integration needs additional verified boundary work |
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

The web client does not answer native approval requests, does not resume unloaded sessions, does not alter global config, and does not retry uncertain mutations. A daemon disconnect fails pending calls and requires reconciliation. Real mutating verification must use a disposable Codex session; no real project session was used by this change.

P1/P2 items such as full native approval response routing, file explorer/attachments, background push notifications, and safe offline resume remain blocked or deferred pending protocol ownership guarantees and additional acceptance evidence. This is not a claim that all Phase 4 capabilities are complete.
