# Workflow acceptance matrix

The complete acceptance operation uses separate evidence layers:

| Layer | Entry point | Evidence boundary |
| --- | --- | --- |
| Unit/component | `cargo test --locked --all-targets` | Rust logic and persistence only |
| Protocol contract | `tests/mock_daemon.rs` | Deterministic Codex 0.173.0-shaped messages |
| Packaged backend | `scripts/compatibility/run.sh --mode backend` | Actual release binary, isolated Unix socket, HTTP/WebSocket/auth boundaries |
| Browser | `corepack npm --prefix web run test:push`, `test:service-worker`, `test:responsive` | Chromium fixtures and real Service Worker lifecycle |
| Real native | Opt-in disposable Codex harness | Not run unless independent native authentication is available |
| Physical device | Operator checklist | Never inferred from browser emulation |
| Release | `scripts/compatibility/run.sh --mode complete` | Artifact, installer, binary matrix, browser, backend and capability reports |

The workflow engine is intentionally manual. CRUD, checkpoint durability,
duplicate-claim rejection and exact-thread safety are covered by Rust and
packaged-backend tests. Full model-driven workflow execution is classified
separately from deterministic mock-daemon evidence.

The complete runner emits JSONL, CSV, Markdown and JUnit compatibility reports,
plus a validated capability report. A `BLOCKED`, `NOT_TESTED`, `UNSUPPORTED` or
`OPERATOR_PENDING` result remains visible and is not converted to success.
