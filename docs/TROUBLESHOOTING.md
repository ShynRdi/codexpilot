# Troubleshooting

Run `codexpilot doctor` first. It reports platform, Codex availability, socket presence, assets, configuration permissions, binding and push readiness without printing secrets.

If no sessions appear, keep the native app-server/TUI running, verify the socket belongs to the same user, and inspect `codexpilot status`. CodexPilot never starts or restarts the daemon.

If iPhone access fails, verify the existing VPN/LAN route, trusted certificate fingerprint, private proxy binding and secure cookies. Do not disable TLS verification or expose the loopback backend.

If Push Enable stalls or fails, inspect stage diagnostics in Notifications. Check secure context, active service worker, browser permission, VAPID subject and outbound push reachability. A submitted push is not proof of physical display.
