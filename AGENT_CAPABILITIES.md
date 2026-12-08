# Agent capability matrix

CodexPilot exposes controls only when the selected provider and instance
advertise the capability. It never simulates an unsupported capability.

| Provider | Discovery | History / resume | Live attach | Control / approvals | Models / usage | Status |
| --- | --- | --- | --- | --- | --- | --- |
| Codex app-server 0.173.0 | Verified through documented RPC | History verified; unloaded ownership intentionally refused | Exact loaded thread verified | Exact-turn steer/interrupt and same-connection approval routing verified; other-client requests fail closed | Model, reasoning, usage and limits verified | Supported baseline |
| ACP-compatible agents | Registry contract planned | Not tested | Not tested | Not tested | Not tested | U05 pending |
| Claude Code | No adapter | — | — | — | — | Unsupported claim; U06 pending |
| OpenCode | No adapter | — | — | — | — | Unsupported claim; U06 pending |
| GitHub Copilot CLI | Read-only GitHub metadata only, not an agent adapter | — | — | — | — | Unsupported claim; U06 pending |
| Gemini CLI | No adapter | — | — | — | — | Unsupported claim; U06 pending |
| Cursor CLI | No adapter | — | — | — | — | Unsupported claim; U06 pending |
| Hermes Agent / Qwen Code | No adapter | — | — | — | — | Unsupported claim; U06 pending |
| Aider | Separate investigation required | — | — | — | — | Blocked pending protocol/terms review |

The provider-neutral model is intentionally additive to the verified Codex
adapter. `AgentCapabilities` is descriptive metadata; it is not permission to
invoke a command. Mutating controls remain subject to exact provider, instance,
session, turn and owning-connection identity checks.
