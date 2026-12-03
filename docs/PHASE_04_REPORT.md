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

## Phase 4C evidence and scope

Phase 4C adds a centralized authenticated approval inbox, bounded Quick Find for live sessions and verified commands, per-session draft preservation, foreground status-change notifications, and a durable browser-local manual task queue. Queue execution is explicitly one-shot: it requires the exact session to be loaded and idle, stops on any error or uncertain response, and never retries or auto-approves. The approval inbox is a navigation surface; actionable responses remain available only inside the exact same-connection conversation card.

The test inventory was reconciled before implementation. Commit `f52fd60` contained 13 unit/binary tests plus 7 mock integration tests (20 total). The merged Phase 4B commit `fb56c9d` contains 17 unit/binary tests plus the same 7 mock integration tests (24 total). No tests were removed or accidentally excluded; the reported change from 20 to 17 compared unit/binary tests with the earlier all-in total. Phase 4C preserves that coverage and adds focused checks during the final validation run.

Phase 4C does not claim safe unloaded-session recovery: the 0.173.0 daemon still does not provide a daemon-wide loaded-thread ownership or explicit unload guarantee. Reliable background Web Push and multi-device authentication remain deferred. Existing device credentials, HTTPS, Caddy and native daemon state are preserved.

## iOS UI release-gate fix

Date: 2026-12-04. This focused fix addresses defects found during physical iPhone PWA use without changing the backend protocol, authentication, HTTPS, Caddy configuration, native daemon, or device credentials.

Confirmed root causes:

- The version-matched `ModelListResponse` exposes `supportedReasoningEfforts` as objects (`reasoningEffort` and `description`), but the old selector rendered each object with `String()`, producing `[object Object]` and invalid settings values.
- Long native titles, paths, previews, and code identifiers were allowed to size implicit grid/flex tracks. Several nested list tracks therefore became wider than the mobile viewport.
- Mobile screen padding and nested scrolling did not reserve one consistent safe-area-aware bottom region, and the model dialog did not have a bounded internal list with a persistent action footer.

Fixes delivered:

- Added a typed, version-matched model catalog normalizer with exact model and reasoning identifiers, native defaults, descriptions, compatibility reconciliation, and malformed-value rejection.
- Replaced the model selector with a searchable, compact picker and accessible reasoning options. The future-turn request is validated and sends native values such as `{ "model": "gpt-5.2", "effort": "high" }`.
- Added structural `min-width: 0`, `minmax(0, 1fr)`, wrapping, truncation, bounded code scrolling, and responsive width constraints across session, activity, workspace, approval, notification, queue, attachment, conversation, and dialog surfaces.
- Made the mobile screen bottom inset safe-area-aware, kept the bottom navigation reachable, and bounded the model dialog to the dynamic viewport with a sticky action footer.
- Bumped the service-worker shell cache to `codexpilot-shell-v7-ios-ui`.

Automated evidence:

- `./node_modules/.bin/tsc --noEmit`: PASS.
- `corepack npm run build`: PASS.
- `corepack npm run test:responsive`: PASS at 320, 375, 390, 402, 414, 430, mobile landscape (844×390), tablet (768×1024), and desktop (1280×900) using Chromium. The fixture uses long session/path/message/code data, structured native reasoning objects, and asserts page width, descendant bounds, critical controls, rendered labels, and the exact outgoing model/settings payload.
- WebKit was not installed on the Debian host, so no WebKit PASS is claimed. Physical iPhone verification remains an operator gate.

The screenshot harness produced local inspection artifacts for the authenticated conversation, model picker, and desktop layout. These artifacts are intentionally outside the repository and contain only disposable fixture data. The remaining physical check is to reload the installed PWA once so it receives the new shell cache, then verify the model picker and final settings scroll on the already trusted/paired device; no re-pairing or certificate change is required.

## iOS keyboard, header, and viewport hotfix

Date: 2026-12-04. The focused follow-up preserves backend contracts, authentication, HTTPS, Caddy, native Codex state, and existing device credentials.

Confirmed physical-use causes and fixes:

- Small editable-control fonts, including the 14px composer, could trigger Safari's focus zoom. The composer is now 16px by default and every mobile input, textarea, select, and contenteditable control is enforced at a computed minimum of 16px without disabling user zoom.
- Conversation layout used a fixed dynamic-height shell without observing the visual viewport. Conversations now feature-detect `VisualViewport`, update a scoped viewport-height variable on resize/scroll, clean up listeners, and preserve an accessible composer/send area during keyboard-like resizing.
- The translucent status-bar layout had no single safe-area-aware conversation chrome boundary. The app reserves the top inset once and uses opaque, sharp top/conversation headers; the native status bar remains enabled.
- Conversation title/path metadata was repeated in the global topbar, conversation bar, and context heading. Conversation mode now renders one compact header with back, title, workspace subtitle, search, status, and more actions. Full path and native facts are behind Session details.
- Quick Find is available from a 44px search control in both the primary header and conversation header. The Latest control is anchored to the message region, so it cannot overlap the growing composer or attachment area.

Hotfix regression evidence:

- `corepack npm --prefix web run test:responsive`: PASS at 320, 375, 390, 402, 414, 430, two reduced-height keyboard-like viewports (390×480 and 414×500), mobile landscape, tablet, and desktop using Chromium.
- The harness checks computed mobile editor font sizes, page and descendant overflow, one conversation header, functional search, composer/send bounds, Latest/composer intersection, long-title wrapping, and reachable model/command modal actions.
- WebKit and physical iPhone keyboard/safe-area behavior are not claimed from this host; those remain operator acceptance steps.
