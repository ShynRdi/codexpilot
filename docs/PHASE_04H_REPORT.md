# Phase 4H — Connected Ecosystem report

## Delivered

- Versioned authentication migration from the legacy single-device JSON record. The existing token remains valid through a SHA-256 verifier, while a mode-0600 legacy backup is created once outside the repository.
- Independent device records with stable IDs, names, creation/last-seen timestamps, conservative limits, one-time pairing codes, attempt limits, authenticated device management and bounded security activity.
- Individual, other-device and all-device revocation. Live event WebSockets periodically revalidate their device verifier and close after revocation; native Codex turns are not interrupted.
- Persistent installation host ID and display name, plus a browser-local direct HTTPS host directory. No credentials are copied and no generic network proxy is exposed.
- Authenticated, device-bound, allow-listed push subscription storage, persistent installation-specific VAPID keys, RFC-compatible encrypted delivery, strict outbound endpoint validation, native-event dispatch, bounded delivery outcomes and a service-worker handler that emits only generic privacy-preserving notification text.
- Device, host, notification, connectivity and security activity screens using the existing premium mobile layout.

## Evidence

- Rust: 43 tests pass (16 library, 20 server, 7 mock-daemon integration; acceptance binaries contain no tests).
- TypeScript compilation and Vite production build: PASS.
- Migration, hashed credential isolation, pairing expiration/endpoint allow-list, VAPID persistence, encrypted-request, endpoint/DNS policy, generic payload, goal-event and delivery identity tests: PASS.
- Existing RPC, authentication, origin, approval, telemetry, productivity and Unix-socket integration tests: PASS.
- Responsive Chromium: 11/11 viewport states passed, including the new ecosystem screens. WebKit is unavailable on the Debian host.
- Fresh inspected screenshots: `/tmp/codexpilot-devices.png`, `/tmp/codexpilot-hosts.png`, `/tmp/codexpilot-notifications.png`, `/tmp/codexpilot-connectivity.png`, `/tmp/codexpilot-security.png`.
- iOS subscription hotfix: bounded stage diagnostics, service-worker failure visibility, existing-key reconciliation, synchronous duplicate-click protection and service-worker cache v14. Browser action regression: 11/11 scenarios passed.
- Service-worker syntax/lifecycle hotfix: corrected the `activate` promise chain, added the verified `goal` notification kind, fail-closed unknown payload handling, source/built `node --check` gates, and real Chromium registration acceptance. Cache v15; lifecycle acceptance passed with an activated worker, controller, shell cache, successful cache upgrade cleanup and no cached API response.

## Classification

- Multi-device authentication and legacy preservation: IMPLEMENTED and automated-tested; deployed migration remains an operator gate because the production cookie must be preserved without exposing it.
- Device revocation and WebSocket invalidation: IMPLEMENTED and server-tested; physical second-device acceptance remains pending.
- Host identity and direct host directory: IMPLEMENTED and local-isolation tested; two independent real installations are not claimed.
- Unified simultaneous multi-host control: DEFERRED. The browser's independent origin/cookie/certificate boundaries are intentionally preserved.
- VAPID key management and encrypted sender: IMPLEMENTED and automated-tested. The sender requires the operator's explicit `CODEXPILOT_VAPID_SUBJECT`; the current deployment does not invent one, so operational delivery is PARTIAL until configured.
- Server-side native event delivery: IMPLEMENTED for verified completion, failure, same-connection approval and native complete-goal events. Usage warnings remain unavailable because no verified server-side warning source is wired.
- Web Push subscription lifecycle and privacy handler: IMPLEMENTED and responsive-tested. Push-service `submitted` outcomes are not physical-device proof.
- Closed-PWA/background iPhone delivery: OPERATOR PENDING. It requires explicit permission, subject configuration and physical-device evidence.
- Physical iPhone subscription flow after the hotfix: OPERATOR PENDING. Chromium proves recovery from rejected and never-resolving stages; it cannot prove WebKit permission prompts or Apple push-service reachability.
- Relay and alternative adapters: BLOCKED/DEFERRED under the zero-cost and no-public-infrastructure constraints.

## Deployment

The existing HTTPS URL, Caddy certificates, native daemon and current pairing are preserved. Only CodexPilot is restarted for deployment. Additional hosting cost: ZERO.
