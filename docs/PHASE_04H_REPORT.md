# Phase 4H — Connected Ecosystem report

## Delivered

- Versioned authentication migration from the legacy single-device JSON record. The existing token remains valid through a SHA-256 verifier, while a mode-0600 legacy backup is created once outside the repository.
- Independent device records with stable IDs, names, creation/last-seen timestamps, conservative limits, one-time pairing codes, attempt limits, authenticated device management and bounded security activity.
- Individual, other-device and all-device revocation. Live event WebSockets periodically revalidate their device verifier and close after revocation; native Codex turns are not interrupted.
- Persistent installation host ID and display name, plus a browser-local direct HTTPS host directory. No credentials are copied and no generic network proxy is exposed.
- Authenticated, device-bound, allow-listed push subscription storage and a service-worker handler that emits only generic privacy-preserving notification text.
- Device, host, notification, connectivity and security activity screens using the existing premium mobile layout.

## Evidence

- Rust: 37 tests pass (16 library, 14 server, 7 mock-daemon integration; acceptance binaries contain no tests).
- TypeScript compilation and Vite production build: PASS.
- Migration, hashed credential isolation, pairing expiration/endpoint allow-list tests: PASS.
- Existing RPC, authentication, origin, approval, telemetry, productivity and Unix-socket integration tests: PASS.
- Responsive Chromium: 11/11 viewport states passed, including the new ecosystem screens. WebKit is unavailable on the Debian host.
- Fresh inspected screenshots: `/tmp/codexpilot-devices.png`, `/tmp/codexpilot-hosts.png`, `/tmp/codexpilot-notifications.png`, `/tmp/codexpilot-connectivity.png`, `/tmp/codexpilot-security.png`.

## Classification

- Multi-device authentication and legacy preservation: IMPLEMENTED and automated-tested; deployed migration remains an operator gate because the production cookie must be preserved without exposing it.
- Device revocation and WebSocket invalidation: IMPLEMENTED and server-tested; physical second-device acceptance remains pending.
- Host identity and direct host directory: IMPLEMENTED and local-isolation tested; two independent real installations are not claimed.
- Unified simultaneous multi-host control: DEFERRED. The browser's independent origin/cookie/certificate boundaries are intentionally preserved.
- Web Push subscription storage and privacy handler: IMPLEMENTED/EXPERIMENTAL. VAPID sending, closed-PWA delivery and physical iPhone notification acceptance are not verified.
- Relay and alternative adapters: BLOCKED/DEFERRED under the zero-cost and no-public-infrastructure constraints.

## Deployment

The existing HTTPS URL, Caddy certificates, native daemon and current pairing are preserved. Only CodexPilot is restarted for deployment. Additional hosting cost: ZERO.
