# Connection guide

The supported deployment is direct private HTTPS:

```text
iPhone Safari/PWA → existing VPN or LAN → private HTTPS host → loopback CodexPilot → native Codex daemon
```

CodexPilot binds its Rust service to loopback and uses the existing restricted Caddy listener for private HTTPS. Do not expose the native daemon, add a wildcard CORS policy, or configure a public tunnel without an explicit operator threat-model review.

For another workstation, deploy an independent CodexPilot installation, give it its own HTTPS certificate and pair the device on that origin. Add its origin under More → Hosts. The browser changes origin when opening that host; cookies, sessions, analytics and device trust remain separate.

Tailscale, user-managed WireGuard, external HTTPS tunnels and a bring-your-own relay remain documented options for operators but are not installed, configured or required by CodexPilot.
