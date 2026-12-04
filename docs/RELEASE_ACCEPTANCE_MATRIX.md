# CodexPilot release acceptance matrix

## Release-preparation overlay

The v1.0.0 release engineering status is tracked separately in
`docs/RELEASE_V1_REPORT.md`. The current tree has passed the mandatory
build, test, browser, Service Worker, package, checksum and installer gates.
Public publication is **NO-GO** pending historical privacy remediation,
license approval and current Rust advisory/license tooling results. Existing
Phase 0–4 evidence below remains unchanged; implementation is not treated as
physical acceptance.

This matrix records evidence for the Phase 0–4H.1 implementation as audited on
the Phase 4I branch. A passing fixture or unit test is not treated as physical
device or real-daemon evidence.

| Capability | Implementation | Security boundary | Automated / mock evidence | Real native / browser evidence | Physical evidence | Status | Limitation |
|---|---|---|---|---|---|---|---|
| Unix-socket RPC correlation | `src/lib.rs`, `tests/mock_daemon.rs` | Typed allow-list; bounded pending requests; no mutation retry | 7 mock-daemon tests | Native 0.173.0 integration evidence in Phase 1/4 reports | N/A | PASS | Native results remain uncertain after disconnect |
| Session discovery and grouping | `src/lib.rs`, `src/server.rs` | Exact thread IDs; unknown metadata preserved | Unit and mock coverage | Real disposable discovery evidence | Operator app access previously reported | PASS | Loaded state can race and is surfaced |
| History and loaded attachment | `src/lib.rs`, session routes | Exact IDs; unloaded mutation refused | Lifecycle mock tests | Real loaded-thread attachment evidence | Operator pending for full checklist | PASS | Unloaded ownership remains deferred |
| Turn submission, steering, interrupt | `src/lib.rs`, session routes | Exact thread and active turn identity | Stale-turn mock test | Real disposable evidence in Phase 1/4 reports | Operator pending for final checklist | PASS | No automatic retries |
| Native approvals | `src/lib.rs`, approval routes | Same native connection; exact request/thread/turn; permissions display-only | Approval identity and fail-closed tests | Real cancel/same-connection evidence | Other-client approval not claimed | PARTIAL | Other-client routing unsupported |
| Model/reasoning/plan/goals/compact/review | `src/commands.rs`, `src/server.rs`, `web/src/App.tsx` | Typed, version-matched operations | Command and server tests | Real disposable native evidence recorded in Phase 4 reports | Usage screen physical gate remains separate | PASS | Installed protocol limits available operations |
| Attachments and workspace explorer | `src/server.rs`, `src/lib.rs` | Content validation, size bounds, symlink/sensitive-path rejection | Image/path tests; 32 MiB turn body cap added in Phase 4I | Native image acceptance recorded in Phase 4B report | Physical picker not separately evidenced | PASS | Text files are explicit untrusted text, not native binary inputs |
| Read-only Git changes | `src/server.rs` | Fixed git executable/args; isolated config; bounded output/time | Server tests | Fixture evidence | Operator pending | PASS | No commit/push/checkout/reset operations |
| Prompt Library | `src/productivity.rs`, `web/src/App.tsx` | Authenticated local SQLite; bounded content; parameterized SQL | Productivity round-trip tests | Browser responsive fixture | Physical acceptance pending | PASS | Prompt content is not telemetry |
| Manual Workflow Builder | `src/productivity.rs`, `src/server.rs` | Transactional checkpoint claim; exact thread/turn; uncertain state stops | Durability and reconciliation tests | Native step execution remains operator-gated | Physical acceptance pending | PARTIAL | No exactly-once guarantee across native RPC boundary |
| Quick Find and favorites | `src/server.rs`, `web/src/App.tsx` | Bounded live/local metadata; no transcript index | Responsive and productivity tests | Browser exact-target fixture evidence | Physical acceptance pending | PASS | Transcript search is not persistently indexed |
| GitHub Center | `src/server.rs` | Verified workspace remote; fixed `/usr/bin/gh` read-only args; timeout/output bounds | Parser and command-safety tests | Authorized real repository acceptance not supplied | Operator pending | PARTIAL | PR/CI data unavailable without local authenticated `gh` |
| Agent Monitor | `src/server.rs`, `web/src/App.tsx` | Read-only sanitized capability disclosure | Protocol compatibility tests | 0.173.0 schema audit | N/A | PARTIAL | Stable agent hierarchy/ownership is not exposed |
| Native telemetry | `src/telemetry.rs`, Usage UI | Separate mode-0600 SQLite; account/source identity; no raw content | 6 telemetry tests | Native rate limits, daily history and live token event verified in Phase 4F | Usage Center physical visual gate pending | PASS | Local live coverage starts at observation time |
| Context monitor | `src/telemetry.rs`, conversation UI | Only compatible native context values; no lifetime-total estimate | Telemetry tests and responsive fixture | Native context only where reported | Physical visual gate pending | PARTIAL | Unreported context remains unavailable |
| Host monitor | `src/server.rs` | Read-only bounded `/proc` metadata; no env/process args | Server/unit coverage | Local service endpoint evidence | Physical acceptance pending | PASS | Disk sampler intentionally unavailable |
| Device authentication and revocation | `src/server.rs` | Hashed verifiers; HttpOnly SameSite cookies; per-device records | Migration, hash isolation, pairing/revocation tests | Existing paired device preserved by reported deployment | Second-device physical gate pending | PASS | No claim of second physical device |
| Host directory | Browser local storage / `web/src/App.tsx` | Direct origin switching; no proxy or credential copying | Responsive fixture | Isolated host design review | Second host not evidenced | PASS | Unified simultaneous control deferred |
| Web Push sender | `src/push.rs`, push routes, `web/public/sw.js` | VAPID/RFC encryption crate; endpoint/DNS/redirect policy; generic payloads | 11 push action tests + Rust push tests + SW tests | Real Chromium SW lifecycle; server delivery pipeline implemented | Operator reported physical notification testing after v15 | PARTIAL | Closed-PWA and native-completion delivery are not separately evidenced |
| Service Worker shell | `web/public/sw.js`, `web/scripts/service-worker-regression.mjs` | Static shell cache only; API no-store | `node --check` public/dist and real Chromium lifecycle | Registration/activation/controller/cache verified | iPhone update/closed state not claimed | PASS | WebKit unavailable on Debian host |
| HTTPS/direct deployment | Caddy user service + loopback Rust service | Restricted interface; local CA; secure cookies; no raw daemon exposure | Health/auth boundary checks | Existing deployment health previously verified | Trusted iPhone access reported | PASS | Certificate trust remains operator-owned |

## Release blockers

No unresolved verified critical/high defects were found within supported
functionality after the Phase 4I fixes. The remaining `PARTIAL` and `OPERATOR
PENDING` rows are explicit protocol, platform, or evidence limitations rather
than hidden implementation claims.

## Phase 5 gate

The code-quality gates are green on this branch. Final Phase 5 authorization
still requires review of this PR and completion or acceptance of the operator
checklist; this branch does not publish or tag the repository.
