# Product capability registry

`tests/acceptance/capability-matrix.json` is a requirements registry, not a
test result. It intentionally contains no manually assigned PASS or evidence
fields. Executable test definitions live in
`tests/acceptance/test-definitions.json`.

Run the executable report only from a completed test run:

```sh
scripts/compatibility/run.sh --mode complete --artifact PATH
```

The generated capability JSON, CSV, Markdown and JUnit files derive each
capability status from the referenced executable test IDs. Missing evidence is
`NOT_TESTED`; mandatory non-PASS or missing results return nonzero. A failed
assertion is emitted as a JUnit `<failure>`, never as a skipped case.

Real native Codex execution and physical-device acceptance remain explicit
optional evidence-boundary rows and are never promoted to PASS by fixtures.
