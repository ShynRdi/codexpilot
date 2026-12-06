# Workflow acceptance evidence

The manual Workflow Engine is accepted through two layers:

| Layer | Entry point | Evidence |
| --- | --- | --- |
| State and durability | `cargo test --all-targets` | Prompt/workflow persistence, exact-thread claims, duplicate protection and checkpoint transitions |
| Packaged browser | `scripts/compatibility/run.sh --mode packaged-browser --artifact PATH` | Chromium against the exact archive and packaged backend, with the deterministic mock daemon |

The packaged browser flow creates/selects the built-in Feature Development
workflow, binds it to a disposable exact thread, executes every supported
manual step, observes `turn/start`, receives deterministic streaming and
completion events, confirms each checkpoint, reloads the browser, restarts the
isolated backend and verifies completion persistence.

The non-final confirmation transition is `ready`; only the final step is
`completed`. This is tested in the Rust productivity test and the browser
flow. The browser layer also verifies restart persistence against the same
disposable database, restored checkpoint turn identity, exact thread binding,
one native dispatch per step, duplicate and stale step rejection, incorrect
thread binding, invalid checkpoint confirmation, native failure, disconnect
and uncertain execution outcomes. Autonomous sequencing and real model-driven
workflow execution are not claimed.
