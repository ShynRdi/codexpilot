# Acceptance gates

## Read-only first
1. `codex --version` and `codex app-server daemon version` (do not restart). Verify same installed and running version; socket exists.
2. `scripts/verify-phase01.sh` (or its exact commands: format, 6 unit + 7 mock integration tests, Clippy, release build and diff check).
3. `cargo run -- probe`: require handshake and loaded IDs. Empty list is not a two-client pass.
4. `cargo run -- sessions`: compare exact directory and thread ID with original TUI. Compare stored/loaded and ensure multiple IDs in one cwd stay distinct. Check `unresolvedLoadedIds` is empty or document exceptions.
5. `cargo run -- status ID` and `cargo run -- history ID`. Verify correct history, no new thread, no daemon restart. Test legacy history separately.

The automated suite is disposable and local: it never connects to the user's daemon. It covers concurrent response correlation, notification interleaving, repeated cursors, RPC errors, identity mismatches, stale turn controls, malformed transport, explicit disconnect, no retry after an uncertain mutation, and fail-closed server requests. A timeout or disconnected mutation is uncertain; do not retry it until fresh status/history reconciliation.

The consolidated real-host command is `scripts/accept-phase01-real.sh`. It creates a 0700 temporary workspace, uses two independent clients, creates a temporary persistent thread, archives that exact thread after successful checks, and prints only sanitized aggregate results. The first harmless bootstrap turn is intentional: Codex 0.172.0 rejects cross-client `thread/resume` for a newly-created zero-turn thread before durable history exists.

## Explicit two-client test
Use a new dedicated scratch directory and open a disposable Codex TUI normally. Send a harmless prompt asking it to reply `PILOT_TUI_OK` without tools or file changes. Identify the exact new loaded ID in sessions; never choose by directory alone. Then `cargo run -- attach ID` while that TUI remains open. Send `send Reply exactly PILOT_REMOTE_OK without tools or file changes.` Verify the **same ID** receives turn/item events, returns to idle and original TUI displays the turn. Send another harmless TUI prompt and confirm the attached client receives it. Test steer/interrupt only on the disposable thread, using the exact active turn ID from the event. Do not interrupt existing work. Do not approve anything automatically; if approval routing changes, stop and record blocker. Verify the original TUI still works after `quit`. Test loss of connection without restarting daemon (e.g. close only pilot client). Do not claim a pass for an unobserved event.

The new-session command is explicit and may be used to prepare a disposable session: `cargo run -- new --cwd /absolute/path/to/scratch`. It does not set approval or sandbox policy. The attach command refuses unloaded threads and refuses steering/interruption until an exact active turn ID has been observed. The harness archives only its own exact test thread after successful validation; it never archives or resumes an unrelated stored session.

## Optional TUI rendering checklist

1. Confirm the CLI and daemon are both 0.172.0 and choose a new scratch workspace; do not use the approval-pending or any real project session. The checklist is supplemental; the two-client app-server acceptance is automated by the command above.
2. Open one disposable TUI session, record only a redacted identity check, and run `cargo run -- sessions` to identify its exact loaded ID.
3. Run `cargo run -- attach REDACTED_ID`; submit one harmless no-tools prompt, confirm both clients receive the same turn events, then steer and interrupt only with the exact observed turn ID.
4. Quit CodexPilot, confirm the original TUI remains usable, and close only the disposable TUI/session when finished.
5. Record PASS/FAIL and method names without committing IDs, prompts, paths, tokens, or raw events.

## Evidence
Record date, CLI version, build/test outcomes, method names, PASS/FAIL, and redacted thread ID consistency in a local report. Do not commit real paths, prompts, socket tokens, raw events, or actual session IDs. Only update ROADMAP after passing tests. Offline resume is deliberately deferred to Phase 4 because ownership and concurrent-writer guarantees are unavailable; this is a scope decision, not implemented functionality.

## PWA and direct-access acceptance

The production frontend is built with `corepack npm --prefix web run build` and served by the Rust release binary with `codexpilot serve`. `scripts/verify-pwa.sh` checks health, pairing, authenticated discovery, exact workspace grouping and, with `CODEXEXPILOT_PWA_TASK_TEST=1`, creates a 0700 disposable workspace/session, submits one harmless task through the HTTP API, reads completion history, and archives only that exact thread.

The remaining operator gate is consolidated:

```sh
CODEXPILOT_BASE_URL=https://WORKSTATION_NAME_OR_PRIVATE_IP \
CODEXPILOT_PAIRING_CODE=PAIRING_CODE_FROM_LOCAL_SERVICE \
CODEXEXPILOT_PWA_TASK_TEST=1 scripts/verify-pwa.sh
```

Then open the same trusted HTTPS URL in iPhone Safari, enter pairing if needed, confirm real discovery/history, use only a disposable workspace for a task, verify streaming/steering/interruption, and use Share → Add to Home Screen. Plain HTTP on a private IP or an untrusted self-signed certificate is not a PASS. The operator must verify the selected private interface and VPN route; no firewall or VPN setting was changed.

## Direct HTTPS evidence

The selected direct listener is configured outside Git through Caddy's user service: Caddy listens only on the operator-selected private interface and proxies to loopback Rust. On the target host, Caddy's locally managed CA issued a leaf certificate whose critical SAN is the confirmed private IP. `curl --cacert <public-root.crt> https://<private-ip>:8443/healthz` returned the service health document; the protected sessions endpoint returned 401 without pairing; and the HTTPS WebSocket upgrade path also returned 401 without pairing. Caddy and CodexPilot are both enabled user services.

The physical iPhone gate remains manual: transfer only the public root certificate, verify the recorded SHA-256 fingerprint, install the profile, enable full trust for the root in iOS settings, connect the existing VPN, pair the device, and add the HTTPS URL to the Home Screen. This is not claimed as completed without the operator's device.

## Phase 4C focused checks

After a release build, the focused checks are:

```sh
corepack npm --prefix web run build
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked --release
git diff --check
```

The Phase 4C UI surfaces are conservative: Approval Center is read/navigation-only until the exact conversation connection owns the request; Quick Find searches live sessions and the allow-listed command registry without indexing transcripts; the local queue requires an explicit per-item Run once action and stops on uncertainty; foreground notices are status-only and local. Do not claim unloaded-session recovery, reliable background push, or multi-device authentication without new native and device evidence.

## Phase 4F intelligence and observability

The Phase 4F frontend build and fixture acceptance command is:

```sh
corepack npm --prefix web run build
corepack npm --prefix web run test:responsive
```

The Usage Center consumes the authenticated `/api/telemetry` endpoint. The endpoint refreshes only documented native read operations, bounds the requested range to one year, and records derived metadata in a local mode-0600 SQLite store. It does not read or write Codex databases. Native account limits, native daily usage and locally observed `thread/tokenUsage/updated` events are shown as separate sources.

The telemetry assertions cover duplicate turn notifications, non-overlapping token categories, multi-bucket rate-limit identity, structured native fixture data, range rendering and mobile bounds. A real-host read-only check should compare the displayed native `account/rateLimits/read` and `account/usage/read` payloads with the Usage Center on a disposable or otherwise read-only operator session. Do not mutate a real project session. Token-usage event attribution is partial when the native notification omits an account ID; the UI and report must retain the partial-coverage label.

The sanitized native comparison harness is:

```sh
workspace=$(mktemp -d /tmp/codexpilot-phase4f-readonly-XXXXXX)
cargo run --locked --bin phase04f_telemetry_acceptance -- --workspace "$workspace" --read-only
rmdir "$workspace"
```

It reports only plan, bucket counts, percentages, duration, reset epoch, daily-bucket count, native summary fields, loaded-thread telemetry availability and normalized persistence. The disposable mutation mode uses one no-tools turn and archives only its exact temporary thread. Its lifecycle matcher follows the 0.173.0 schema: token usage uses top-level threadId/turnId, while turn completion uses nested turn.id. The final bounded run observed and parsed both events, matched exact redacted identities, persisted one coherent usage snapshot, and rejected duplicate inflation. Lower counter regressions are marked incomplete and excluded from trusted totals.

No historical usage backfill, automatic compaction, spending action, model switching, or limit reset is implemented. Host disk metrics are reported unavailable when no safe unprivileged sampler is configured. WebKit and physical iPhone verification remain separate operator gates when unavailable on the Debian host.

## iOS UI release-gate regression

The focused frontend regression command is:

```sh
corepack npm --prefix web run test:responsive
```

It serves the production build with disposable authenticated fixtures and checks page-level horizontal bounds, overflowing descendants, critical control bounds, screen navigation, the structured reasoning-effort display, the exact future-turn settings request, computed mobile editor font sizes, one conversation header, functional search, keyboard-like composer bounds, and Latest/composer separation. The checked Chromium matrix is 320, 375, 390, 402, 414, 430, reduced-height keyboard-like viewports, mobile landscape, tablet, and desktop. WebKit is not installed on the Debian validation host; physical iPhone keyboard and safe-area verification is therefore reported separately and is not inferred from Chromium.

## Phase 4G engineering productivity

Automated evidence on the Phase 4G branch includes Rust store/server tests, TypeScript compilation, Vite production build and the existing responsive fixture. The store tests cover default seeding, prompt round trips, explicit variable-bearing bodies, manual workflow execution persistence and checkpoint transitions. Server tests cover GitHub remote allow-list parsing. The responsive fixture remains the source of truth for the existing 11 viewport states; new productivity screens use the same mobile-safe CSS primitives and authenticated API boundary.

The real-daemon surface is unchanged: productivity routes do not start, resume, steer or interrupt Codex turns. A real authorized GitHub repository and physical iPhone visual acceptance are operator gates. Agent hierarchy is BLOCKED by the installed 0.173.0 protocol surface and is reported as unavailable rather than simulated.

## Phase 4G.1 productivity completion

The focused completion evidence is:

```sh
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
corepack npm --prefix web run build
corepack npm --prefix web run test:responsive
```

The automated suite contains 34 passing Rust tests, TypeScript compilation and 11/11 Chromium responsive states. New server coverage exercises the durable native-step claim/bind/reconcile path and refuses a second claim after a checkpoint is awaiting the operator. GitHub remote parsing remains allow-listed; the running service reads PR/CI/issue/release metadata only through fixed local `gh` commands. Quick Find result assertions preserve exact IDs for sessions, prompts and workflows. The native audit is schema-matched to Codex 0.173.0 and returns only sanitized agent metadata/event kinds.

The remaining acceptance gates are intentionally separate: one operator-run disposable native workflow step through the deployed service, an authorized real GitHub workspace check, and physical iPhone visual acceptance. WebKit is unavailable on the Debian build host. No native daemon restart or real project mutation is required for the automated evidence.

## Phase 4H connected ecosystem

Phase 4H adds a versioned device trust store without changing the native daemon. Before production restart, confirm the existing configuration is outside the repository and allow the service to create its one-time mode-0600 migration backup. The current browser cookie must remain authenticated after migration; do not request or record the token.

Automated checks cover legacy migration, hashed verifier preservation, independent revocation, pairing challenge expiry/attempt limits, VAPID key persistence, encrypted request construction, generic event payloads, push endpoint/DNS policy and the existing authentication/RPC/Unix-socket suites. The responsive browser command remains:

```sh
corepack npm --prefix web run test:responsive
```

Operator checklist:

1. From the already paired device, open More → Devices and create an additional pairing code.
2. Pair a second browser/device on the same trusted HTTPS origin and confirm both devices appear independently.
3. Revoke only the second device; confirm its API refresh and WebSocket reconnect fail while the original device remains usable.
4. Add a second HTTPS origin under More → Hosts only if an independent CodexPilot installation exists. Confirm navigation changes origin and does not merge sessions.
5. If testing notifications, grant permission explicitly and record only whether the browser accepted it. Closed-PWA/background delivery remains unverified unless observed on the physical iPhone.
6. For actual delivery, set an operator-owned `CODEXPILOT_VAPID_SUBJECT` in the untracked systemd environment, restart only CodexPilot, enable notifications on the current device, use Send test, and record the sanitized outcome (`submitted`, `rejected`, `expired` or `unavailable`).

The Web Push subscription regression is exercised through the actual Enable interaction:

```sh
corepack npm --prefix web run test:push
```

It covers successful registration, permission denial and timeout, service-worker failure and readiness timeout, existing-subscription reuse, browser rejection and timeout, late completion, backend response delay and duplicate clicks. These are browser fixtures; they do not replace physical iPhone delivery evidence.

The real worker lifecycle gate is:

```sh
corepack npm --prefix web run test:service-worker
```

It uses the actual built service-worker script without mocking `ServiceWorkerContainer`, registration, activation or controller state. It verifies activation, `navigator.serviceWorker.ready`, controller acquisition, shell cache initialization/upgrades and that API responses are not cached.

Do not claim unified multi-host control, relay support or physical notification delivery from browser fixtures or a `submitted` push-service response alone.

## Phase 4I final quality gate

The Phase 4I release matrix is in [RELEASE_ACCEPTANCE_MATRIX.md](RELEASE_ACCEPTANCE_MATRIX.md).
The focused audit reports are [SECURITY_AUDIT.md](SECURITY_AUDIT.md),
[PERFORMANCE_BENCHMARKS.md](PERFORMANCE_BENCHMARKS.md),
[KNOWN_LIMITATIONS.md](KNOWN_LIMITATIONS.md), and
[OPERATOR_ACCEPTANCE.md](OPERATOR_ACCEPTANCE.md). The quality gate runs:

```sh
cargo fmt --all -- --check
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked --release
web/node_modules/.bin/tsc -p web/tsconfig.json --noEmit
corepack npm --prefix web run build
corepack npm --prefix web run test:push
corepack npm --prefix web run test:responsive
corepack npm --prefix web run test:service-worker
find web/public web/dist -type f -name '*.js' -print0 | xargs -0 -n1 node --check
git diff --check
```

The Debian host has no WebKit installation; Chromium results are not promoted
to physical iPhone or WebKit evidence. Native protocol limitations, physical
device gates and the operator-reported post-v15 notification test are classified
separately in the matrix rather than folded into automated PASS claims.
