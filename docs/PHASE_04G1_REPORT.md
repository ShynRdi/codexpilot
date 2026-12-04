# Phase 4G.1 — Productivity completion report

## Scope

Phase 4G.1 completes the remaining productivity surfaces on top of the merged Phase 4G implementation. It does not change authentication, HTTPS, native daemon configuration, native session storage, approval policy, or the Phase 4F telemetry store.

## Delivered

- GitHub Center now reads repository pull requests, CI runs, issues and latest release through fixed, read-only `gh` argument arrays. The repository is still derived from the exact verified workspace remote; non-GitHub remotes are rejected.
- Workflow steps can be explicitly executed against the selected exact thread. The workflow snapshot and checkpoint are transactionally claimed before the native turn is started, the returned exact turn ID is persisted, and terminal native events reconcile the checkpoint. RPC failure or identity mismatch becomes `uncertain`; no mutation is retried.
- Operator checkpoints can explicitly confirm, pause or cancel the current step. Repeated claims of an awaiting checkpoint are refused, and step state survives service restart in the mode-0600 productivity SQLite store.
- Quick Find now returns live sessions and the typed native command registry in addition to local productivity records. Selecting a result navigates to the exact session, prompt or workflow record.
- The native Agent Monitor audit is version-matched to Codex 0.173.0. It reads only thread metadata and sanitized `subAgentActivity`/`collabAgentToolCall` item metadata. Agent actions remain disabled because ownership semantics are not verified.
- Mobile productivity layouts were checked again after the completion changes; action labels remain reachable and the existing iOS-safe layout rules are preserved.

## Evidence

- Rust: 34 tests pass (16 library, 11 server, 7 mock-daemon integration; acceptance binaries contain no tests).
- TypeScript compilation: PASS.
- Vite production build: PASS.
- Responsive browser fixture: 11/11 Chromium states PASS, including mobile, keyboard-like, landscape, tablet and desktop states. The fixture also verified model settings requests and page bounds.
- Clippy with warnings denied: PASS.
- Version-matched native audit: Codex CLI/app-server 0.173.0. Thread metadata and subagent event shapes are parsed without exposing prompt or tool content.
- GitHub CLI safety: fixed `/usr/bin/gh`, isolated environment, read-only subcommands, bounded output and timeout. The authenticated local CLI check is read-only; repository-specific acceptance remains dependent on the operator's authorized workspace and GitHub access.

## Safety and limitations

Workflow execution is manual and exact-thread bound. A native turn completion proves only that the native turn completed; it does not prove the engineering objective succeeded. A timeout, disconnect or identity mismatch is uncertain and must be reconciled by the operator. There is no exactly-once guarantee across the native RPC boundary.

The Agent Monitor is a compatibility/read-only surface. Codex 0.173.0 provides agent-related metadata and event item shapes, but CodexPilot does not invent hierarchy, per-agent token accounting or controls when the data is absent. Physical iPhone acceptance and real disposable native workflow execution remain operator gates; WebKit is unavailable on the Debian build host.

## Deployment

The release frontend and Rust binary use the existing CodexPilot service and HTTPS endpoint. Native Codex is not restarted. Existing pairing, certificates, telemetry and productivity databases are preserved. Additional hosting cost: ZERO.
