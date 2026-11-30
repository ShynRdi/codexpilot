# Phase 0/1 engineering report

Date of this report: 2026-11-30.

## Repository validation

| Gate | Result | Evidence |
|---|---|---|
| Rust format | AUTOMATED TEST PASS | `cargo fmt --all -- --check` completed without changes |
| Unit tests | AUTOMATED TEST PASS | 6 passed |
| Mock Unix-socket integration | AUTOMATED TEST PASS | 6 passed |
| Clippy | AUTOMATED TEST PASS | `cargo clippy --locked --all-targets -- -D warnings` passed |
| Release build | AUTOMATED TEST PASS | `cargo build --locked --release` completed successfully |
| Diff whitespace | AUTOMATED TEST PASS | `git diff --check` completed successfully |

The automated suite covers request correlation, concurrent callers, notification interleaving, pagination cursor loops, RPC errors, identity mismatches, explicit new threads, stale turn actions, malformed transport, clean disconnect, and no retry after an uncertain mutation response. It uses disposable mock Unix sockets and no Codex credentials or private session data.

## Real-host evidence available before this finalization

The repository already records Debian 13 / Linux x86_64 discovery evidence for Codex CLI/app-server 0.172.0: handshake, stored/loaded discovery, workspace grouping, status, history, loaded-thread attachment, and baseline build/lint. That evidence did not include a real two-client mutation test.

## Finalization read-only host check

On 2026-11-30, the installed CLI and managed daemon both reported 0.172.0. CodexPilot's documented read-only commands completed without restarting or mutating the daemon: handshake `ok`, 3 loaded IDs, 6 workspace groups, 18 discovered rows, 0 unresolved loaded IDs, `snapshotMayRace: false`, one status read, and one history read returning 125 turns. No IDs, paths, prompts, or raw events were recorded here. No existing session was attached or mutated.

## Current verdict

- Phase 0: MANUAL ACCEPTANCE REQUIRED. The architecture and automated transport/lifecycle safeguards are implemented; a disposable real TUI must still confirm same-thread bidirectional events and safe disconnect.
- Phase 1: MANUAL ACCEPTANCE REQUIRED. Core session/task controls and regression coverage are implemented; real-host task steering/interruption, approval routing observation, and legacy-history verification remain operator gates.
- Offline resume: BLOCKED BY SAFETY LIMITATION. It is deliberately not implemented because ownership and concurrent-writer safety cannot be established.
- Phase 2: NOT READY TO START until the manual gates above are completed and the owner accepts the documented local-only security boundary.
