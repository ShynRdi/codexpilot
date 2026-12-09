# Connection providers

CodexPilot's connection layer is provider-neutral but consent-gated. Detection
is read-only. Installation, third-party login, public exposure and repair must
be explicit operator actions with provider-specific review.

| Provider | Detect | Configure / lifecycle | Endpoint | Current disposition |
| --- | --- | --- | --- | --- |
| Loopback | Verified | Existing service configuration | `127.0.0.1` | Default and supported |
| LAN / existing VPN | Configuration and health only | Operator-managed | Private HTTPS origin | Supported when independently secured |
| Trusted reverse proxy / Caddy | Existing configuration evidence | Operator-managed | Private HTTPS | Existing v1 path; optional |
| Tailscale Serve/Funnel | Read-only executable detection | Structured scoped `serve`/`funnel` route plan; no global reset | Provider endpoint | Command contract + scoped removal tested; real account not tested |
| Cloudflare named tunnel | Read-only executable detection | Owned `cloudflared tunnel --no-autoupdate run <resource>` child; retained handle required for stop | Provider endpoint | Start contract tested; real connector/DNS not tested |
| Quick Tunnel | Experimental only | Explicit opt-in future integration | Ephemeral endpoint | U03 pending; public exposure gate |
| Public IP + trusted TLS | Not inferred | Operator-managed | Public HTTPS | Requires explicit security acceptance |
| DDNS | Not managed | Operator-managed | DNS hostname | U03 pending |
| Built-in HTTPS | Direct certificate/key flags | Existing process only | Configured bind | Verified path; certificate ownership stays external |

The service never copies credentials between hosts, proxies one host through
another, or logs pairing codes, cookies, tunnel tokens or raw agent data.

Connection configuration is schema-versioned and atomically written under an
exclusive local lock. A persisted PID is never treated as ownership evidence.
Tailscale removal repeats only the configured endpoint and target; it never
calls provider-wide `reset`. Cloudflare stop refuses to target a connector
owned by another CodexPilot process because no unambiguous cross-process handle
is retained.
