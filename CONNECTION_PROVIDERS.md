# Connection providers

CodexPilot's connection layer is provider-neutral but consent-gated. Detection
is read-only. Installation, third-party login, public exposure and repair must
be explicit operator actions with provider-specific review.

| Provider | Detect | Configure / lifecycle | Endpoint | Current disposition |
| --- | --- | --- | --- | --- |
| Loopback | Verified | Existing service configuration | `127.0.0.1` | Default and supported |
| LAN / existing VPN | Configuration and health only | Operator-managed | Private HTTPS origin | Supported when independently secured |
| Trusted reverse proxy / Caddy | Existing configuration evidence | Operator-managed | Private HTTPS | Existing v1 path; optional |
| Tailscale Serve/Funnel | Not installed by CodexPilot | Guided future integration | Provider endpoint | U03 pending; no automatic login |
| Cloudflare named tunnel | Not installed by CodexPilot | Guided future integration | Provider endpoint | U03 pending; no automatic login |
| Quick Tunnel | Experimental only | Explicit opt-in future integration | Ephemeral endpoint | U03 pending; public exposure gate |
| Public IP + trusted TLS | Not inferred | Operator-managed | Public HTTPS | Requires explicit security acceptance |
| DDNS | Not managed | Operator-managed | DNS hostname | U03 pending |
| Built-in HTTPS | Direct certificate/key flags | Existing process only | Configured bind | Verified path; certificate ownership stays external |

The service never copies credentials between hosts, proxies one host through
another, or logs pairing codes, cookies, tunnel tokens or raw agent data.
