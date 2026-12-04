# Direct multi-host directory

CodexPilot supports a local directory of direct HTTPS host origins. The directory stores only a display name, HTTPS origin, favorite flag and local timestamps. It never stores cookies, bearer tokens, native Codex credentials or push keys.

Opening a host navigates the browser to that host's own origin. Each installation has a persistent host ID and independent device authentication. Host status is unknown until the browser reaches that origin; CodexPilot does not perform server-side probes and does not proxy arbitrary URLs.

Host URLs must be HTTPS origins without embedded credentials, paths, query strings or fragments. Existing LAN/private-VPN access remains the supported connection method. Unified simultaneous cross-origin control, public relays and automatic VPN/tunnel configuration are deferred because they would weaken browser trust boundaries or require infrastructure outside this zero-cost deployment.
