# Phase 4F — Intelligence & Observability

Status: implementation complete and deployed; native telemetry acceptance passed on the bounded disposable-turn check. Physical iPhone Usage Center observation remains an operator gate.

## Native data sources

The implementation is matched to the installed Codex app-server protocol version `0.173.0` and uses documented native client methods and notifications:

- `account/rateLimits/read` — account identity, ordinary-usage eligibility, and both the legacy bucket and `rateLimitsByLimitId` buckets.
- `account/usage/read` — native daily usage buckets and the native summary. This is displayed separately from locally observed per-turn telemetry.
- `thread/tokenUsage/updated` — typed `ThreadTokenUsage` with `last`, `total`, and optional `modelContextWindow` values.
- `turn/completed`, `turn/failed`, and `turn/interrupted` — locally observed lifecycle outcomes.
- Loaded-session discovery — sanitized workspace basename and model metadata only, for attribution.

Token totals use the native `last` breakdown per (account, thread, turn) source identity. The store retains one coherent snapshot selected by the greatest reported `last.totalTokens`; it does not independently maximize component fields. Cached input, cache-write input and reasoning output remain reported fields/subsets and are never added to `totalTokens`. Duplicate notifications preserve the first observation timestamp and update no row twice. A lower counter for the same source marks that observation incomplete and excludes it from trusted totals. The native `total` breakdown is retained only as part of the parsed notification and is not summed as another turn. Lifetime cumulative counters are not used as context occupancy.

## Delivered

- A mode-0600 SQLite telemetry store beside the configured CodexPilot configuration.
- Versioned migration table, bounded indexed observations, rate-limit snapshots, daily native usage buckets, session metadata, and lifecycle events.
- Authenticated `GET /api/telemetry?from=UNIX&to=UNIX`, with a maximum one-year range and native refresh on demand.
- Usage Center navigation for native limits, reset countdowns, local coverage, observed token totals, daily bars, model/workspace attribution, and workstation health.
- Context indicator in live conversations when the native thread reports compatible context usage; otherwise it explicitly says unavailable.
- High-limit warning language that is informational only. CodexPilot does not switch models, spend credits, reset limits, compact automatically, or retry mutations.
- Metadata-only privacy boundary: no prompts, responses, raw tool output, credentials, uploaded files, or absolute workspace paths are persisted in telemetry.
- Responsive fixture coverage for the Usage Center and the existing mobile layout matrix.

## Coverage and limitations

Collection begins when CodexPilot observes a supported event or refreshes native usage. Historical native backfill is not assumed. Native account usage is not merged into the locally observed turn ledger. A missing model, workspace, context value, rate-limit window, or host metric is shown as unavailable rather than inferred. Disk sampling is intentionally unavailable in this unprivileged implementation.

The telemetry database is local to one CodexPilot configuration and is not a native Codex database. It is not modified by undocumented SQLite access to Codex state. Account separation is represented by native account IDs for account-level snapshots; locally observed events remain partial when the daemon does not include an account ID in the event.

## Verification evidence

- Rust: 16 library tests + 7 binary tests + 7 mock Unix-socket integration tests passed (`cargo test --locked --all-targets`), 30 executed tests total. The mock transport suite required host permission because it binds disposable Unix sockets.
- Frontend TypeScript: `./node_modules/.bin/tsc --noEmit` passed.
- Frontend production build: Vite build passed.
- Responsive Chromium harness: 11/11 viewports passed, including 320/375/390/402/414/430 px, keyboard-like heights, mobile landscape, tablet, and desktop. It includes realistic structured reasoning objects and native-shaped telemetry fixtures.
- Clippy with warnings denied and the locked release build passed in the final validation run.
- WebKit and physical iPhone Usage Center acceptance are not claimed on the Debian host.

## Final native comparison

The sanitized read-only harness queried the installed daemon without creating a session and reported:

- Account plan: `plus`.
- Distinct native rate-limit buckets: `1` after avoiding double-counting the backward-compatible single bucket alongside `rateLimitsByLimitId`.
- Primary window: `4%` used, `96%` remaining, `300` minutes, native reset epoch recorded by the harness.
- Native daily usage buckets: `128`.
- Native lifetime token summary: reported by the daemon and kept separate from local per-turn observations.
- Loaded threads: `3`; loaded thread reads exposed no token-usage or context-window payload at the time of the check.
- Normalized rate snapshots: persisted and recovered after SQLite reopen.

The corrected disposable one-turn harness created and archived only its own temporary thread. The version-matched schemas were applied precisely: token usage matches top-level params.threadId/params.turnId, while lifecycle completion matches params.threadId/params.turn.id. Sanitized diagnostics observed thread/tokenUsage/updated and turn/completed, matched both identities, recorded zero token parse failures and zero broadcast lag, and accepted completion regardless of notification order. Duplicate ingestion was idempotent, persistence survived SQLite reopen, and workspace/model attribution passed. A preceding read-only refresh temporarily returned the native token usage profile fetch timed out; the single bounded mutation attempt subsequently returned native usage successfully, and no retry loop was performed.

The native account usage schema was also verified: dailyUsageBuckets contain date-keyed token totals, summary contains lifetime/peak/streak values, and optional threadUsage is estimated billing data. Native historical account data remains separate from locally observed turn data; no overlapping totals are added. One real token event reported a model context window, so the context indicator is available when native context data is present and remains unavailable rather than inferred otherwise.

The Usage Center fixture was captured and visually inspected at `/tmp/codexpilot-usage.png`, alongside the existing iPhone, model-picker and desktop fixtures. The 11-viewport Chromium regression remains green. Physical iPhone/WebKit acceptance is still operator evidence, not inferred from Chromium.

## PR and CI repair

`main` was already an ancestor and PR #6 is clean after refresh. The existing Rust CI workflow received only a `workflow_dispatch` trigger so the missing check could be run through GitHub Actions without changing its test steps. The manual CI run `47241048177` passed on `13b61ad`; this diagnostic adds local fixes after that run and requires one final CI run on the new commit. PR #6 remains open and unmerged.

## Security review notes

The telemetry endpoint is behind the existing device authentication and no-store response middleware. The endpoint calls only allow-listed native read methods. The local database file is mode `0600`; the service never logs its contents. The UI keeps native limits and local observations visibly separate. No mutation is retried, and no approval or sandbox policy is changed.

