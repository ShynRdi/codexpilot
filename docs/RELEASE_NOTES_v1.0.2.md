# CodexPilot v1.0.2 — Workflow Reliability & Executable Acceptance

CodexPilot v1.0.2 is a focused maintenance release. It contains the verified
manual Workflow Engine state-transition fixes and the executable acceptance
framework used to validate the packaged application.

## Changes

- Corrects non-final manual workflow checkpoint transitions.
- Persists and verifies workflow checkpoints across disposable backend restart.
- Rejects duplicate, stale, wrong-thread and invalid checkpoint operations.
- Records native failure, disconnect and uncertain workflow outcomes fail-closed.
- Exercises the exact packaged frontend and Rust backend through Chromium and a
  deterministic version-matched mock daemon.
- Derives capability status from artifact-bound executable evidence rather than
  static registry claims.
- Adds an authoritative CI gate requiring all mandatory evidence and seven Linux
  binary environments.
- Preserves the v1.0.1 Linux x86_64 GLIBC compatibility baseline.

## Compatibility

The verified native Codex target remains Debian 13 Linux x86_64 with Codex CLI
0.173.0 and its app-server socket available to the same user. Linux binary
matrix results are ELF compatibility evidence, not native Codex or service
manager support claims. This project remains independent of OpenAI and requires
Codex CLI to be installed and operated separately.

## Upgrade

The installer preserves configuration, device trust, VAPID keys, SQLite stores
and workflow checkpoints. Verify `SHA256SUMS` before installing and use the
documented rollback procedure if activation fails.

The release artifact checksum and source commit are published in the GitHub
Release manifest.
