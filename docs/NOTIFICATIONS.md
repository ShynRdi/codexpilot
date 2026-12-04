# Notifications

CodexPilot supports opt-in standards-based Web Push for authenticated devices. The browser subscription is bound to the current device, stored in the mode-0600 application configuration, and removed on device revocation or an expired push-service response.

The sender uses the maintained Rust `web-push` implementation for VAPID signing and RFC-compatible payload encryption. Requests are limited to Apple, Mozilla and Google browser push-service domains, use HTTPS with normal certificate verification, pin the validated DNS address for the request, do not follow redirects, use an eight-second timeout and are bounded to four concurrent sends.

## Operator setup

The installation creates a persistent private VAPID key at the configuration directory's `vapid.json` with mode 0600. The private key is never returned by the API or written to logs. A stable public key is returned only to an authenticated device through `/api/auth/push/status`.

The operator must explicitly provide a valid VAPID subject; CodexPilot never invents an email address:

```text
CODEXPILOT_VAPID_SUBJECT=mailto:operator@example.invalid
```

Use an operator-controlled `mailto:` subject or HTTPS subject in the untracked systemd environment file, then restart only `codexpilot.service`. Do not rotate the generated `vapid.json`; changing it invalidates existing browser subscriptions.

Without this setting, subscription registration remains possible but delivery is reported as `unavailable` and the UI shows that sender setup is required.

## iOS subscription diagnostics

The Enable action is explicitly user initiated and calls `Notification.requestPermission()` before any awaited work when permission is still undecided. It reports each bounded stage: browser capability, permission, service-worker readiness, existing-subscription lookup, browser push-service subscription, device registration and verification. Native browser operations are bounded in the UI; a late browser result is observed without an automatic retry or a second backend registration. Service-worker registration failures are surfaced in the diagnostics panel instead of being discarded.

The panel reports only sanitized state—secure context, standalone mode, permission, worker/controller availability, PushManager, subscription presence, VAPID public-key availability, current stage and elapsed time. It never displays endpoints, encryption keys, credentials or VAPID private material. A different existing application-server key is left untouched and explained to the operator.

The shell worker cache is currently v15. The CI and local acceptance gates run `node --check` against both `web/public/sw.js` and the built `web/dist/sw.js`, plus a real Chromium ServiceWorker registration test that verifies activation, controller acquisition, shell caching, cache upgrade cleanup and API no-store behavior.

## Events and privacy

The server sends generic payloads for verified native `turn/completed`, `turn/failed`, same-connection `pilot/approval/request`, and native `thread/goal/updated` events whose goal status is `complete`. Account usage warnings are not sent because no verified server-side warning source is currently wired. Duplicate event identities are suppressed per process and retained in a bounded per-subscription delivery history.

Payloads contain only an allow-listed kind such as `completed`, `failed`, `approval`, `goal` or `test`. They contain no prompts, commands, source, paths, session identifiers, credentials or account data. Notification clicks open the same application origin and require ordinary authenticated review before any action.

Delivery outcomes are `submitted`, `rejected`, `expired` or `unavailable`. `submitted` means the browser push service accepted the request; it does not prove that an iPhone displayed it. There is no automatic mutation retry and no exactly-once delivery guarantee.

## Physical iPhone acceptance

1. Open the installed PWA over the existing trusted HTTPS origin.
2. Open More → Notifications and choose Enable.
3. Grant iOS notification permission.
4. Send a test notification and verify it while the PWA is backgrounded.
5. Verify closed-PWA delivery where supported by the installed iOS version.
6. Tap the notification and confirm it opens the same CodexPilot origin.
7. Use a disposable native turn to verify a real completion notification.

Physical background and closed-PWA delivery are operator evidence gates. Browser fixtures and a successful push-service HTTP response do not certify them.
