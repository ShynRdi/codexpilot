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
  if (test.status === "PASS" && (!test.startedAt || !Number.isFinite(test.durationMs) || !Array.isArray(test.assertions) || test.assertions.length === 0)) {
    throw new Error(`PASS result lacks executable evidence metadata: ${test.id}`);
  }
  if (testMap.has(test.id)) throw new Error(`duplicate executable result: ${test.id}`);
  testMap.set(test.id, test);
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
const mandatoryFailures = tests.filter((test) => test.mandatory && test.status !== "PASS");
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
