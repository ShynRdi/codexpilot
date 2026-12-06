# Complete executable acceptance framework

This branch makes CodexPilot acceptance evidence executable. The capability matrix is a requirements registry; it is not a result file and contains no manually assigned PASS states.

## Evidence flow

1. `tests/acceptance/capability-matrix.json` defines supported capabilities and references executable test IDs.
2. `tests/acceptance/test-definitions.json` defines the evidence layer, preconditions, mandatory status and assertions for each test.
3. Test runners emit timestamped JSONL results with the source commit, artifact identity, environment, duration and assertions.
4. `aggregate-results.mjs` validates and records the evidence.
5. `capability-report.mjs` derives capability status only from those results. Missing evidence is `NOT_TESTED`; a mandatory non-PASS result fails the gate.
6. `render-results.mjs` writes JSON, CSV, Markdown and JUnit reports. Failed cases are JUnit failures, not skipped cases.
7. `final-gate.mjs` derives the mandatory set from `test-definitions.json`, binds every result to the candidate manifest/source revision, and requires all seven binary-matrix environments before producing the authoritative report.

Run the focused negative gate with:

```sh
scripts/compatibility/test-gate.sh
```

Run the complete suite against an exact release archive with:

```sh
scripts/compatibility/run.sh --mode complete --artifact /path/to/codexpilot-v1.0.1-linux-x86_64.tar.gz
```

For complete installer acceptance, provide both the candidate archive and the published previous-release pair:

```sh
CODEXPILOT_PREVIOUS_ARTIFACT=/path/to/codexpilot-v1.0.0-linux-x86_64.tar.gz \
CODEXPILOT_PREVIOUS_CHECKSUMS=/path/to/v1.0.0/SHA256SUMS \
scripts/compatibility/run.sh --mode complete --artifact /path/to/codexpilot-v1.0.1-linux-x86_64.tar.gz
```

The packaged-browser layer extracts the supplied archive without rebuilding its frontend, starts that packaged Rust executable against a disposable Unix-socket mock daemon, and drives the real application with Chromium. It covers authentication, visible application state, native `turn/start` observation, manual workflow execution, checkpoints, reload persistence and backend restart recovery.

The workflow acceptance also executes fail-closed negative paths for duplicate and
stale steps, incorrect thread binding, invalid checkpoint confirmation, native
failure, native disconnect and uncertain native execution. Restart recovery is
verified against the same disposable SQLite database and browser authentication:
the unfinished execution's current step, checkpoints and bound thread are read
after restart, remaining steps are dispatched, and the native request count is
checked for duplicates.

## Evidence boundary

The local host can run Rust, frontend, mock-daemon and Chromium checks. Docker access is required for the seven-distribution binary matrix and is therefore executed in the compatibility workflow when unavailable locally. The mock daemon proves protocol and application behavior, not real model execution. Real native Codex and physical-device acceptance remain separate opt-in/operator evidence layers.

The published v1.0.1 archive is immutable. During this acceptance work it exposed a real non-final manual workflow state-transition defect; the narrow correction is covered by Rust and packaged-browser acceptance on the corrected candidate. The official archive failure is retained as evidence rather than converted into a PASS.

The authoritative CI gate fails when a required report is absent, stale, bound to
another artifact, missing provenance, unsuccessful, or missing any required
Linux distribution. A `complete` run cannot be narrowed with `--distro`; use
`binary` for a single-distribution probe so partial evidence cannot be reported
as full matrix acceptance.
