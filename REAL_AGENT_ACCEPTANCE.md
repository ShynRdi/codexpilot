# Real-agent acceptance runbook

This runbook is intentionally operator-controlled. CodexPilot does not install
agents, extract credentials, automate login, or issue paid model requests.
Detection and probe are read-only and do not send prompts.

## Safe start command

Use a disposable configuration and an approved synthetic or disposable
workspace. Replace the executable path only with an operator-verified local
installation:

```sh
accept_root=$(mktemp -d)
workspace=$(mktemp -d)
CODEXPILOT_AGENTS_CONFIG="$accept_root/agents.json" \
  cargo run --locked -- agents configure opencode \
    --executable "$(command -v opencode)" \
    --instance rc-opencode \
    --workspace "$workspace"
CODEXPILOT_AGENTS_CONFIG="$accept_root/agents.json" \
  scripts/real-agent-acceptance.sh rc-opencode
```

The final command is the exact safe command to begin real-agent acceptance:

```sh
CODEXPILOT_AGENTS_CONFIG="$accept_root/agents.json" scripts/real-agent-acceptance.sh rc-opencode
```

It runs `agents detect`, `agents doctor`, a bounded `--version` probe, ACP v1
initialize/capability negotiation, and owned-process shutdown. It never sends a
model prompt.

## Provider matrix

| Provider | Executable | Fixed arguments | Current evidence | Real acceptance prerequisite |
| --- | --- | --- | --- | --- |
| Codex | existing native app-server | native transport | Existing verified baseline | Existing native daemon and operator authorization |
| Claude Code | `claude-agent-acp` | none | MANIFEST_VALIDATED | Installed compatible adapter v0.115.1 and supported Anthropic auth |
| OpenCode | `opencode` | `acp` | MANIFEST_VALIDATED / fixture launch mapping | Installed OpenCode and its own auth |
| GitHub Copilot CLI | `copilot` | `--acp` | MANIFEST_VALIDATED / fixture launch mapping | Authenticated local Copilot CLI |
| Antigravity CLI | `agy` | `acp` | MANIFEST_VALIDATED / fixture launch mapping | Installed CLI and provider auth |
| Gemini CLI | `gemini` | `--acp` or explicit legacy `--experimental-acp` | MANIFEST_VALIDATED / mapping tests | Version-matched installed CLI and auth |
| Cursor Agent | `agent` or `cursor-agent` | `acp` | MANIFEST_VALIDATED / fixture launch mapping | Version/platform with documented ACP |
| Qwen Code | `qwen` | `--acp` | MANIFEST_VALIDATED / fixture launch mapping | Installed version with ACP and auth |
| Hermes Agent | `hermes` | `acp` | MANIFEST_VALIDATED / fixture launch mapping | Installed Hermes CLI; no gateway interference |
| Custom ACP | operator-selected canonical executable | operator-fixed structured args | FIXTURE_VERIFIED | Explicit local executable, args, and approved roots |

## Evidence rules

- `MANIFEST_VALIDATED` means only that the documented launch contract is
  represented locally.
- `FIXTURE_VERIFIED` means the CodexPilot adapter and deterministic executable
  fixture exercised the contract.
- `REAL_HANDSHAKE_VERIFIED` requires a real installed executable completing ACP
  initialize and capability negotiation.
- `REAL_SESSION_VERIFIED` requires an authorized disposable upstream session.
- Authentication-required, unsupported-version, and unavailable states must be
  recorded as blockers, not upgraded to success.

After a successful no-prompt probe, any real prompt/session test must be
started manually from the isolated server/PWA and must use a disposable
workspace. Do not reuse production `agents.json`, cookies, databases,
credentials, or real workspaces.
