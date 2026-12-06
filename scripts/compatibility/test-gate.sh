#!/usr/bin/env bash
set -Eeuo pipefail

repo=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/codexpilot-gate.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
matrix="$repo/tests/acceptance/capability-matrix.json"
reporter="$repo/scripts/compatibility/capability-report.mjs"

node - "$tmp" "$matrix" <<'NODE'
const fs = require("node:fs");
const [dir, matrixPath] = process.argv.slice(2);
const matrix = JSON.parse(fs.readFileSync(matrixPath, "utf8"));
const required = matrix.filter((row) => row.mandatory).map((row) => row.testIds).flat();
const pass = [...new Set(required)].map((id) => ({ id, status: "PASS", mandatory: true, assertions: ["negative-gate fixture"], detail: "fixture", startedAt: new Date().toISOString(), durationMs: 1, sourceCommit: "negative-test", runId: "negative-gate", environment: { kind: "negative-test" } }));
fs.writeFileSync(`${dir}/pass.json`, JSON.stringify({ sourceCommit: "negative-test", tests: pass }));
const fail = pass.map((test) => test.id === "backend.auth" ? { ...test, status: "FAIL", detail: "intentional assertion failure" } : test);
fs.writeFileSync(`${dir}/fail.json`, JSON.stringify({ sourceCommit: "negative-test", tests: fail }));
const missing = pass.filter((test) => test.id !== "backend.auth");
fs.writeFileSync(`${dir}/missing.json`, JSON.stringify({ sourceCommit: "negative-test", tests: missing }));
NODE

node "$reporter" --matrix "$matrix" --results "$tmp/fail.json" --report-dir "$tmp/fail-report" >/dev/null 2>&1 && { echo "FAIL: mandatory failure produced a green gate" >&2; exit 1; } || true
grep -q '<failure' "$tmp/fail-report/capability-matrix.xml"
if grep -q '<skipped.*FAIL' "$tmp/fail-report/capability-matrix.xml"; then
  echo "FAIL: JUnit converted failure to skipped" >&2
  exit 1
fi
node "$reporter" --matrix "$matrix" --results "$tmp/missing.json" --report-dir "$tmp/missing-report" >/dev/null 2>&1 && { echo "FAIL: missing mandatory evidence produced a green gate" >&2; exit 1; } || true
node "$reporter" --matrix "$matrix" --results "$tmp/pass.json" --report-dir "$tmp/pass-report" >/dev/null
echo "acceptance-gate-negative-tests=PASS"
