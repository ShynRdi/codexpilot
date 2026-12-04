# Phase 4F — Intelligence & Observability

Status: implementation complete and deployed; final acceptance is partial because the installed daemon did not emit a representative live token-usage notification during the bounded disposable-turn check.

## Native data sources

The implementation is matched to the installed Codex app-server protocol version `0.173.0` and uses documented native client methods and notifications:

- `account/rateLimits/read` — account identity, ordinary-usage eligibility, and both the legacy bucket and `rateLimitsByLimitId` buckets.
- `account/usage/read` — native daily usage buckets and the native summary. This is displayed separately from locally observed per-turn telemetry.
- `thread/tokenUsage/updated` — typed `ThreadTokenUsage` with `last`, `total`, and optional `modelContextWindow` values.
- `turn/completed`, `turn/failed`, and `turn/interrupted` — locally observed lifecycle outcomes.
- Loaded-session discovery — sanitized workspace basename and model metadata only, for attribution.

Token totals use the native `last.totalTokens` value per `(threadId, turnId)` source identity. Cached input and reasoning output are retained as reported subsets and are never added to total tokens. Duplicate notifications update the same row rather than creating a second observation. Lifetime cumulative counters are not used as context occupancy.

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

- Rust: 14 library tests + 7 binary tests + 7 mock Unix-socket integration tests passed (`cargo test --locked --all-targets`), 28 executed tests total. The mock transport suite required host permission because it binds disposable Unix sockets.
- Frontend TypeScript: `./node_modules/.bin/tsc --noEmit` passed.
- Frontend production build: Vite build passed.
- Responsive Chromium harness: 11/11 viewports passed, including 320/375/390/402/414/430 px, keyboard-like heights, mobile landscape, tablet, and desktop. It includes realistic structured reasoning objects and native-shaped telemetry fixtures.
- Clippy and release build are required final gates and are recorded only after the final validation run.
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

The disposable one-turn harness created and archived only its own temporary thread. It waited 90 seconds for a matching `thread/tokenUsage/updated` event and completed-turn lifecycle event, but no matching token notification was observed. The harness failed closed and did not claim token-event PASS. No additional retry or real-project mutation was performed. Consequently, live input/output/cached/reasoning token comparison and context-usage comparison remain blocked by native event availability in this acceptance run; the typed parser, duplicate handling, subset semantics and account-isolation tests remain automated.

The Usage Center fixture was captured and visually inspected at `/tmp/codexpilot-usage.png`, alongside the existing iPhone, model-picker and desktop fixtures. The 11-viewport Chromium regression remains green. Physical iPhone/WebKit acceptance is still operator evidence, not inferred from Chromium.

## PR and CI repair

`main` was already an ancestor and PR #6 is clean after refresh. The existing Rust CI workflow received only a `workflow_dispatch` trigger so the missing check could be run through GitHub Actions without changing its test steps. The normal `pull_request` run `47240529493` and manual run `47240572917` passed on final commit `31202b4`; PR #6 remains open and unmerged.

## Security review notes

The telemetry endpoint is behind the existing device authentication and no-store response middleware. The endpoint calls only allow-listed native read methods. The local database file is mode `0600`; the service never logs its contents. The UI keeps native limits and local observations visibly separate. No mutation is retried, and no approval or sandbox policy is changed.

