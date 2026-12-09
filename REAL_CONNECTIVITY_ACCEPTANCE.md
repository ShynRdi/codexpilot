# Real-connectivity acceptance runbook

Connectivity acceptance is host-local and operator-controlled. It does not
reset Tailscale, modify unrelated tunnel resources, copy credentials, or enable
public exposure implicitly.

## Safe start command

Begin with a private loopback configuration in a disposable file:

```sh
accept_root=$(mktemp -d)
CODEXPILOT_CONNECTION_CONFIG="$accept_root/connections.json" \
  CODEXPILOT_NONINTERACTIVE=1 \
  cargo run --locked -- setup --provider loopback --bind 127.0.0.1:8787
CODEXPILOT_CONNECTION_CONFIG="$accept_root/connections.json" \
  scripts/real-connectivity-acceptance.sh loopback
```

The exact command that begins provider lifecycle acceptance is:

```sh
CODEXPILOT_CONNECTION_CONFIG="$accept_root/connections.json" scripts/real-connectivity-acceptance.sh loopback
```

It checks status, runs diagnostics, starts the selected configured provider,
checks status again, and stops only the owned resource.

## Provider commands

| Provider | Real acceptance command shape | Required evidence |
| --- | --- | --- |
| Loopback | `setup --provider loopback` then runbook script | HTTP reachability and auth |
| Existing VPN/LAN | configure host-local bind/HTTPS, then runbook script | Trusted private route and HTTPS |
| Tailscale Serve | `setup --provider tailscale-serve --endpoint https://...`, then script | Authenticated Tailscale, exact Serve route, scoped stop |
| Tailscale Funnel | explicit public consent plus security preflight, then script | Operator consent, HTTPS, external reachability |
| Cloudflare Named Tunnel | `setup --provider cloudflare-named-tunnel --tunnel-name <owned-name>`, then script | Owned tunnel/domain, connector startup, cross-process stop |
| Direct IP/DDNS | configured HTTPS endpoint, then script | Inbound reachability, trusted certificate, NAT/CGNAT result |
| Reverse proxy | existing operator-managed reverse proxy, then script | HTTPS, secure cookies, WebSocket upgrade |
| Quick Tunnel | explicit experimental setup only | Ephemeral URL disclosure; never persistent default |

For a named Cloudflare tunnel, the operator must first create or select an
eligible owned tunnel through Cloudflare's own authenticated tooling. Then use
an isolated configuration:

```sh
CODEXPILOT_CONNECTION_CONFIG="$accept_root/connections.json" \
  CODEXPILOT_NONINTERACTIVE=1 \
  cargo run --locked -- setup \
    --provider cloudflare-named-tunnel \
    --bind 127.0.0.1:8787 \
    --tunnel-name codexpilot-acceptance
CODEXPILOT_CONNECTION_CONFIG="$accept_root/connections.json" \
  scripts/real-connectivity-acceptance.sh cloudflare-named-tunnel
```

For public providers, add `CODEXPILOT_PUBLIC_EXPOSURE_CONSENT=yes` only after
reviewing the exact HTTPS endpoint and security preflight. Never use a
production tunnel or domain for this run.

## Ownership and rollback assertions

- `connections.json` is written atomically under an exclusive lock.
- Managed process records contain a random owner token, PID locator, process
  creation identity, executable fingerprint, and exact structured arguments.
- A later stop verifies creation identity and executable before termination.
- A mismatched, exited, or unrelated process is refused.
- Tailscale removal repeats only the configured endpoint and never invokes
  `tailscale reset`.
- Cloudflare stop never uses an undocumented global/resource CLI stop command;
  it uses the verified owned process record.

Real accounts, domains, external network exposure, and physical-device HTTPS
trust are not exercised by the automated release-candidate run.
