# Acceptance gates

## Read-only first
1. `codex --version` and `codex app-server daemon version` (do not restart). Verify same installed and running version; socket exists.
2. `cargo fmt`, `cargo test`, `cargo clippy --all-targets -- -D warnings`.
3. `cargo run -- probe`: require handshake and loaded IDs. Empty list is not a two-client pass.
4. `cargo run -- sessions`: compare exact directory and thread ID with original TUI. Compare stored/loaded and ensure multiple IDs in one cwd stay distinct. Check `unresolvedLoadedIds` is empty or document exceptions.
5. `cargo run -- status ID` and `cargo run -- history ID`. Verify correct history, no new thread, no daemon restart. Test legacy history separately.

## Explicit two-client test
Use a new dedicated scratch directory and open a disposable Codex TUI normally. Send a harmless prompt asking it to reply `PILOT_TUI_OK` without tools or file changes. Identify the exact new loaded ID in sessions; never choose by directory alone. Then `cargo run -- attach ID` while that TUI remains open. Send `send Reply exactly PILOT_REMOTE_OK without tools or file changes.` Verify the **same ID** receives turn/item events, returns to idle and original TUI displays the turn. Send another harmless TUI prompt and confirm the attached client receives it. Test steer/interrupt only on the disposable thread, using the exact active turn ID from the event. Do not interrupt existing work. Do not approve anything automatically; if approval routing changes, stop and record blocker. Verify the original TUI still works after `quit`. Test loss of connection without restarting daemon (e.g. close only pilot client). Do not claim a pass for an unobserved event.

## Evidence
Record date, CLI version, build/test outcomes, method names, PASS/FAIL, and redacted thread ID consistency in a local report. Do not commit real paths, prompts, socket tokens, raw events, or actual session IDs. Only update ROADMAP after passing tests. Phase 1 also requires offline-resume ownership safety and error/legacy compatibility verification.
