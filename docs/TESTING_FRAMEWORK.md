# Executable acceptance framework

The maintained entrypoint is:

```sh
./scripts/compatibility/run.sh --mode complete --artifact PATH
```

Modes:

- `binary`: required Linux distribution matrix; `--distro` selects one known distribution.
- `installer`: release installer and lifecycle checks.
- `browser`: existing source-level push, Service Worker and responsive suites.
- `backend`: actual packaged executable against the deterministic version-matched Unix-socket mock daemon.
- `unit`: Rust unit/integration tests used as executable capability evidence.
- `packaged-browser`: exact archive checksum, packaged frontend/backend, Chromium and manual Workflow Engine flow.
- `full`: binary, installer, browser and packaged backend checks.
- `complete`: unit, binary, installer, browser, packaged backend, packaged browser and capability reporting.

Every run writes `results.jsonl`, `executable-results.json`, CSV, Markdown and
JUnit reports. Each result includes a stable test ID, source commit, artifact
SHA-256, environment, timestamp, duration, assertions and status. Supported
statuses are `PASS`, `FAIL`, `BLOCKED`, `SKIPPED`, `NOT_TESTED` and
`UNSUPPORTED`.

`tests/acceptance/capability-matrix.json` is only the requirements registry.
`tests/acceptance/test-definitions.json` defines executable evidence layers,
preconditions and assertions. `capability-report.mjs` derives capability
status from actual result files and rejects stale PASS records without
execution metadata. Missing mandatory evidence and mandatory non-PASS results
return nonzero. `test-gate.sh` contains negative tests for both conditions and
for the JUnit failure/skipped distinction. `final-gate.mjs` is the CI release
gate: it derives mandatory evidence from the executable definition registry,
requires the candidate manifest and SHA-256 to match every result, requires
source/run/environment provenance, and requires all seven Linux binary
environments. It writes the single authoritative report only after all
mandatory evidence passes.

The packaged browser test verifies the official archive checksum, extracts the
archive without rebuilding its frontend, starts the packaged Rust executable,
connects it to a disposable deterministic mock daemon over a Unix socket, and
drives Chromium through pairing, session data and every manual workflow step.
It observes native-shaped requests and streamed completion events, persists
operator checkpoints, reloads the browser, restarts the disposable backend,
and records the result. It is not real model execution evidence.

In CI, the same candidate archive is reused by the unit, installer, binary,
browser, packaged-backend and packaged-browser jobs. The final gate consumes
their result artifacts and fails on missing, stale, mismatched or non-PASS
mandatory evidence. A single-distro selection is intentionally rejected for
`full` and `complete` modes.

Use separate opt-in infrastructure for real Codex acceptance. Never mount
production sockets, credentials, CODEX_HOME, databases or sessions. Physical
device acceptance is operator evidence only.
