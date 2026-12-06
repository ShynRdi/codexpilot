#!/usr/bin/env node
import { readFile, mkdir, writeFile } from "node:fs/promises";
import { resolve } from "node:path";

const args = process.argv.slice(2);
const value = (name, fallback) => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : fallback; };
const matrixPath = resolve(value("--matrix", "tests/acceptance/capability-matrix.json"));
const definitionsPath = resolve(value("--definitions", "tests/acceptance/test-definitions.json"));
const resultsPath = value("--results", "");
const reportDir = resolve(value("--report-dir", "compatibility-results/capability"));
const validateOnly = args.includes("--validate-only");
const expectedSourceCommit = value("--expected-source-commit", "");
const expectedArtifactSha256 = value("--expected-artifact-sha256", "");
const expectedRunId = value("--expected-run-id", "");
const requiredEnvironments = value("--required-environments", "").split(",").map((item) => item.trim()).filter(Boolean);
const matrix = JSON.parse(await readFile(matrixPath, "utf8"));
const definitions = JSON.parse(await readFile(definitionsPath, "utf8"));
if (!Array.isArray(definitions) || definitions.length === 0) throw new Error("executable test definitions are empty");
const definitionIds = new Set();
for (const definition of definitions) {
  for (const field of ["id", "layer", "mandatory", "preconditions", "assertions"]) if (!(field in definition)) throw new Error(`missing ${field} for test definition`);
  if (definitionIds.has(definition.id)) throw new Error(`duplicate test definition: ${definition.id}`);
  definitionIds.add(definition.id);
}
if (!Array.isArray(matrix) || matrix.length === 0) throw new Error("capability registry is empty");
const ids = new Set();
for (const row of matrix) {
  for (const field of ["id", "group", "source", "workflow", "testIds", "mandatory"]) if (!(field in row)) throw new Error(`missing ${field} for ${row.id || "capability"}`);
  if (ids.has(row.id)) throw new Error(`duplicate capability id: ${row.id}`);
  if (!Array.isArray(row.testIds)) throw new Error(`testIds must be an array for ${row.id}`);
  for (const testId of row.testIds) if (!definitionIds.has(testId)) throw new Error(`unknown executable test ${testId} for ${row.id}`);
  if ("status" in row || "evidence" in row) throw new Error(`static acceptance status/evidence is forbidden for ${row.id}`);
  ids.add(row.id);
}
const referencedDefinitions = new Set(matrix.flatMap((row) => row.testIds));
const unreferencedMandatoryDefinitions = definitions
  .filter((definition) => definition.mandatory && !referencedDefinitions.has(definition.id))
  .map((definition) => definition.id);
if (unreferencedMandatoryDefinitions.length) throw new Error(`mandatory executable definitions are not referenced by the capability registry: ${unreferencedMandatoryDefinitions.join(", ")}`);
if (validateOnly) {
  console.log(JSON.stringify({ validatedCapabilities: matrix.length, validatedTests: definitions.length }));
  process.exit(0);
}
const results = resultsPath ? JSON.parse(await readFile(resolve(resultsPath), "utf8")) : { tests: [] };
const allowed = new Set(["PASS", "FAIL", "BLOCKED", "SKIPPED", "NOT_TESTED", "UNSUPPORTED"]);
const tests = Array.isArray(results.tests) ? results.tests : [];
const testMap = new Map();
for (const test of tests) {
  if (typeof test.id !== "string" || !allowed.has(test.status)) throw new Error(`invalid executable result: ${JSON.stringify(test)}`);
  const definition = definitions.find((candidate) => candidate.id === test.id);
  if (!definition) throw new Error(`execution result has no registered definition: ${test.id}`);
  if (test.status === "PASS" && (!test.startedAt || !Number.isFinite(test.durationMs) || !Array.isArray(test.assertions) || test.assertions.length === 0)) {
    throw new Error(`PASS result lacks executable evidence metadata: ${test.id}`);
  }
  if (!test.sourceCommit || !test.runId || !test.environment || typeof test.environment !== "object") {
    throw new Error(`execution result lacks provenance metadata: ${test.id}`);
  }
  if (test.layer && test.layer !== definition.layer) throw new Error(`execution layer mismatch for ${test.id}: ${test.layer} != ${definition.layer}`);
  if (expectedSourceCommit && test.sourceCommit !== expectedSourceCommit) throw new Error(`stale source revision for ${test.id}`);
  if (expectedRunId && test.runId !== expectedRunId) throw new Error(`unexpected test run for ${test.id}`);
  if (expectedArtifactSha256 && test.artifactSha256 !== expectedArtifactSha256) throw new Error(`artifact mismatch for ${test.id}`);
  if (testMap.has(test.id)) throw new Error(`duplicate executable result: ${test.id}`);
  testMap.set(test.id, test);
}
if (results.sourceCommit && expectedSourceCommit && results.sourceCommit !== expectedSourceCommit) throw new Error("report source revision does not match expected source revision");
if (results.artifact?.sha256 && expectedArtifactSha256 && results.artifact.sha256 !== expectedArtifactSha256) throw new Error("report artifact does not match expected artifact");
for (const environment of requiredEnvironments) {
  if (!tests.some((test) => test.status === "PASS" && (test.distribution === environment || test.environment?.distribution === environment))) {
    throw new Error(`required environment evidence is missing: ${environment}`);
  }
}
const statusFor = (row) => {
  if (row.testIds.length === 0) return "NOT_TESTED";
  const executions = row.testIds.map((id) => testMap.get(id));
  if (executions.some((test) => !test)) return "NOT_TESTED";
  const statuses = executions.map((test) => test.status);
  if (statuses.some((status) => status === "FAIL")) return "FAIL";
  if (statuses.some((status) => status === "BLOCKED")) return "BLOCKED";
  if (statuses.some((status) => status === "UNSUPPORTED")) return "UNSUPPORTED";
  if (statuses.some((status) => status === "SKIPPED")) return "SKIPPED";
  return statuses.every((status) => status === "PASS") ? "PASS" : "NOT_TESTED";
};
const rows = matrix.map((row) => ({ ...row, status: statusFor(row), executions: row.testIds.map((id) => testMap.get(id) || { id, status: "NOT_TESTED", missing: true }) }));
const counts = Object.fromEntries([...allowed].map((status) => [status, rows.filter((row) => row.status === status).length]));
const mandatoryDefinitions = new Set(definitions.filter((definition) => definition.mandatory).map((definition) => definition.id));
const mandatoryFailures = tests.filter((test) => mandatoryDefinitions.has(test.id) && test.status !== "PASS");
const missingMandatory = rows.filter((row) => row.mandatory && row.status !== "PASS");
const report = { generatedAt: new Date().toISOString(), sourceCommit: results.sourceCommit || null, artifact: results.artifact || null, total: rows.length, counts, mandatoryFailures, missingMandatory: missingMandatory.map((row) => row.id), rows };
await mkdir(reportDir, { recursive: true });
await writeFile(resolve(reportDir, "capability-matrix.json"), JSON.stringify(report, null, 2) + "\n");
const csv = ["id,group,status,mandatory,tests,source", ...rows.map((row) => [row.id, row.group, row.status, row.mandatory, row.testIds.join(" "), row.source].map((v) => `"${String(v).replaceAll('"', '""')}"`).join(","))].join("\n") + "\n";
await writeFile(resolve(reportDir, "capability-matrix.csv"), csv);
const markdown = ["# Executed capability acceptance report", "", `Source commit: **${results.sourceCommit || "unknown"}**`, `Total registered capabilities: **${rows.length}**`, "", "| ID | Status | Mandatory | Executed test IDs |", "| --- | --- | --- | --- |", ...rows.map((row) => `| ${row.id} | ${row.status} | ${row.mandatory ? "yes" : "no"} | ${row.testIds.join(", ") || "none"} |`), "", `Mandatory gate: **${mandatoryFailures.length || missingMandatory.length ? "FAIL" : "PASS"}**`, ""].join("\n");
await writeFile(resolve(reportDir, "capability-matrix.md"), markdown);
const esc = (v) => String(v).replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll("\"", "&quot;");
const junit = ["<?xml version=\"1.0\" encoding=\"UTF-8\"?>", `<testsuite name=\"codexpilot-capabilities\" tests=\"${rows.length}\">`, ...rows.map((row) => {
  if (row.status === "PASS") return `  <testcase classname=\"${esc(row.group)}\" name=\"${esc(row.id)}\"/>`;
  if (["FAIL", "PARTIAL"].includes(row.status)) return `  <testcase classname=\"${esc(row.group)}\" name=\"${esc(row.id)}\"><failure message=\"${esc(row.status)}\">${esc(row.executions.map((test) => test.detail || test.status).join("; "))}</failure></testcase>`;
  return `  <testcase classname=\"${esc(row.group)}\" name=\"${esc(row.id)}\"><skipped message=\"${esc(row.status)}\"/></testcase>`;
}), "</testsuite>", ""].join("\n");
await writeFile(resolve(reportDir, "capability-matrix.xml"), junit);
console.log(JSON.stringify({ total: rows.length, counts, mandatoryFailures: mandatoryFailures.map((test) => test.id), missingMandatory: missingMandatory.map((row) => row.id), reportDir }));
if (mandatoryFailures.length || missingMandatory.length) process.exitCode = 1;
