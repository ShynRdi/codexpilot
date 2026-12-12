# Agent capability matrix

CodexPilot exposes controls only when the selected provider and instance
advertise the capability. It never simulates an unsupported capability.

| Provider | Discovery | History / resume | Live attach | Control / approvals | Models / usage | Status |
| --- | --- | --- | --- | --- | --- | --- |
| Codex app-server 0.173.0 | Verified through documented RPC | History verified; unloaded ownership intentionally refused | Exact loaded thread verified | Exact-turn steer/interrupt and same-connection approval routing verified; other-client requests fail closed | Model, reasoning, usage and limits verified | Supported baseline |
| OpenCode | Manifest + fixed `opencode acp`; negotiated at runtime | Fixture/runtime path; upstream session not tested | Managed only | Negotiated only | Negotiated only | MANIFEST_VALIDATED; FIXTURE_VERIFIED for launch mapping |
| Claude Code | Manifest + locally installed `claude-agent-acp` | Requires adapter handshake | Managed only | Negotiated only | Negotiated only | MANIFEST_VALIDATED; no real executable/account in this environment |
| GitHub Copilot CLI | Manifest + fixed `copilot --acp` | Requires authenticated local CLI | Managed only | Negotiated only | Negotiated only | MANIFEST_VALIDATED; public-preview/account acceptance open |
| Gemini CLI | Manifest + fixed `gemini --acp`; explicit legacy flag supported | Requires installed-version handshake | Managed only | Negotiated only | Negotiated only | MANIFEST_VALIDATED; legacy/current real handshake not tested |
| Antigravity CLI | Manifest + fixed `agy acp` | Requires installed-version handshake | Managed only | Negotiated only | Negotiated only | MANIFEST_VALIDATED; account acceptance open |
| Cursor Agent | Manifest + version-gated `agent acp`/`cursor-agent acp` | Requires installed-version handshake | Managed only | Negotiated only | Negotiated only | MANIFEST_VALIDATED; platform/version acceptance open |
| Hermes Agent | Manifest + fixed `hermes acp` | Requires installed-version handshake | Managed only | Negotiated only | Negotiated only | MANIFEST_VALIDATED; gateway isolation acceptance open |
| Qwen Code | Manifest + fixed `qwen --acp` | Requires installed-version handshake | Managed only | Negotiated only | Negotiated only | MANIFEST_VALIDATED; real handshake not tested |
| Custom ACP | Host-local canonical executable and structured args | Negotiated at runtime | Managed only | Negotiated only | Negotiated only | FIXTURE_VERIFIED through the existing executable ACP fixture |
| Aider | Separate investigation required | — | — | — | — | Blocked pending protocol/terms review |

The provider-neutral model is intentionally additive to the verified Codex
adapter. Built-in manifests are launch contracts, not capability evidence.
`AgentCapabilities` remains empty/unsupported until the managed runtime returns
a valid ACP initialize response. Mutating controls remain subject to exact
provider, instance, session, turn and owning-connection identity checks.

Host-local management commands are available as `agents list`, `detect`,
`configure`, `enable`, `disable`, `doctor` and `probe`. `probe` performs only a
version check and ACP initialize/shutdown; it never sends a model prompt or
reads provider credentials.
