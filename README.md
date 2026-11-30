# CodexPilot

Rust-first, self-hosted control plane for existing Codex CLI sessions. The future mobile PWA will use this core rather than spawning independent Codex agents. The initial CLI is a development/acceptance harness, not the final mobile UI.

## Status
Initial Phase 0/1 source. **Real-daemon discovery verified on Debian 13; not release-ready.** On Codex CLI/app-server 0.172.0, the Rust build, five automated tests, Clippy, real RPC handshake and session discovery passed. Sixteen sessions across four workspaces were discovered, including one daemon-loaded thread waiting on approval. Shared-thread task delivery, live two-client events and remaining acceptance gates are still pending. See ROADMAP.md for evidence and docs/ACCEPTANCE.md for the disposable-thread procedure.

## Local development (Linux/macOS Unix sockets)
Install a current stable Rust toolchain using your normal package manager or https://rustup.rs/. Keep existing Codex and TUI running. Do not use sudo for the client.

```sh
cargo fmt
cargo test
cargo clippy --all-targets -- -D warnings
cargo run -- probe
cargo run -- sessions
cargo run -- status THREAD_ID
cargo run -- history THREAD_ID
cargo run -- attach THREAD_ID
```

`--socket PATH` or `CODEXPILOT_SOCKET` overrides the default `$CODEX_HOME/app-server-control/app-server-control.sock` (default CODEX_HOME is `$HOME/.codex`). The client connects to an existing socket only; no lifecycle commands. The socket uses a WebSocket handshake over a Unix stream, not newline-delimited JSON over the socket. The documented handshake is `initialize` followed by `initialized`.

`attach` is explicit and only attempts to attach to an already-loaded thread using the documented `thread/resume` RPC. Keep the TUI open; a concurrent unload can race the check. Test only on a disposable thread. In the attached client: `status`, `send TEXT`, `steer TURN_ID TEXT`, `interrupt TURN_ID`, `quit`. These are local harness commands, not shell commands. Server requests are shown but not answered; approval routing needs validation before nontrivial tasks. Use the existing TUI for approvals when supported. A lost connection or timed-out mutation must be reconciled before retrying; this client does not auto-retry.

`loadedOnDaemon` means loaded on the daemon, not proof that a terminal window is open. Stored threads and independently managed processes are not equivalent. Unknown/missing workspaces are explicitly identified. The client does not automatically resume unloaded threads. Output can include private prompts and paths: never upload unredacted output. History support for old/legacy threads is not yet verified. Event delivery may lag; read fresh state/history after a gap. There is no HTTP listener or mobile access yet.

See [ROADMAP](ROADMAP.md), [acceptance procedure](docs/ACCEPTANCE.md), and [official App Server docs](https://learn.chatgpt.com/docs/app-server). The upstream source is https://github.com/openai/codex/tree/main/codex-rs/app-server-transport.
