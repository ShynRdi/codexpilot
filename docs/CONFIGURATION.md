# Configuration reference

Linux user-service configuration is read from `~/.config/codexpilot/codexpilot.env`; safe defaults are loopback binding and user-owned state.

| Variable | Purpose |
| --- | --- |
| `CODEXPILOT_BIND` | Explicit listener address; default `127.0.0.1:8787`. |
| `CODEXPILOT_CONFIG` | Auth/device configuration path. |
| `CODEXPILOT_WEB_DIR` | Built frontend directory. |
| `CODEXPILOT_SOCKET` | Existing Codex app-server socket override. |
| `CODEX_HOME` | Native Codex home used for socket discovery. |
| `CODEXPILOT_TLS_CERT` / `CODEXPILOT_TLS_KEY` | Optional direct TLS files; prefer a trusted proxy. |
| `CODEXPILOT_SECURE_COOKIES` | Set true when HTTPS terminates at a trusted proxy. |
| `CODEXPILOT_VAPID_SUBJECT` | Operator-owned `mailto:` or HTTPS subject for Web Push. |

Secrets, devices, VAPID keys, telemetry and productivity databases are created beside service state with restrictive permissions. Do not put secrets in Git.
