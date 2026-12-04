# Known limitations and accepted scope

- Codex 0.173.0 does not establish daemon-wide ownership for unloaded stored
  threads. Resume is explicit and exact-thread bound; no implicit resume or
  automatic new-thread fallback is performed.
- Approval responses are supported only for recognized requests arriving on
  the CodexPilot-owned native connection. Other-client and permission requests
  remain display-only and must be answered by the owning native client.
- Agent hierarchy, ownership and per-agent token attribution are not exposed
  reliably by the installed protocol, so Agent Monitor remains read-only and
  capability-disclosing.
- GitHub PR/CI metadata requires an already authenticated local `gh`; no GitHub
  login or token import is performed.
- Web Push submission is standards-based and encrypted, but HTTP submission
  does not prove that a physical device displayed the notification. Closed-PWA,
  background and native-completion delivery require device evidence.
- Local telemetry begins when a supported event is observed. Native aggregate
  historical daily usage is kept separate and is not added to the local ledger.
  Missing values are unavailable/partial rather than zero.
- Context occupancy is shown only when compatible native measurements exist;
  lifetime token totals are never used as a context estimate.
- The host directory switches between independently authenticated direct HTTPS
  origins. Unified simultaneous multi-host control and relays are deferred.
- Disk health is reported unavailable because no portable unprivileged sampler
  is enabled.
- WebKit is not installed on the Debian validation host. Chromium responsive
  and real Service Worker results do not constitute physical iPhone acceptance.
- Phase 5 release packaging, licensing, public publication and signed release
  work are intentionally not started by this quality-gate branch.
