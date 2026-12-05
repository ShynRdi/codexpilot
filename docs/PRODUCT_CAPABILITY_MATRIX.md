# Product capability matrix

This is the maintained product inventory for v1.0.1 acceptance. The source of
truth is [`tests/acceptance/capability-matrix.json`](../tests/acceptance/capability-matrix.json).
Each row has a stable identifier, source location, user workflow, test entry
point, evidence class and explicit status. `PARTIAL`, `NOT_TESTED` and
`OPERATOR_PENDING` are never treated as `PASS`.

Generate the machine-readable and human-readable report with:

```sh
scripts/compatibility/capability-report.mjs \
  --matrix tests/acceptance/capability-matrix.json \
  --report-dir compatibility-results/capability
```

The current inventory contains product routes, CLI surfaces, native controls,
frontend workflows, release tooling and explicit evidence-boundary rows. Real
Codex execution requires a separately authenticated disposable native setup;
the packaged mock-daemon layer is not substituted for it.
