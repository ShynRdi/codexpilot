#!/usr/bin/env node
import { readFile, mkdir, writeFile } from "node:fs/promises";
import { dirname, resolve } from "node:path";

const args = process.argv.slice(2);
const value = (name, fallback) => {
  const index = args.indexOf(name);
  return index >= 0 ? args[index + 1] : fallback;
};
const matrixPath = resolve(value("--matrix", "tests/acceptance/capability-matrix.json"));
const reportDir = resolve(value("--report-dir", "compatibility-results/capability"));
const allowed = new Set(["PASS", "FAIL", "BLOCKED", "SKIPPED", "NOT_TESTED", "UNSUPPORTED", "PARTIAL", "OPERATOR_PENDING"]);
const rows = JSON.parse(await readFile(matrixPath, "utf8"));
if (!Array.isArray(rows) || rows.length === 0) throw new Error("capability matrix is empty");
const ids = new Set();
for (const row of rows) {
  for (const field of ["id", "group", "source", "workflow", "test", "status", "evidence"]) {
    if (typeof row[field] !== "string" || !row[field].trim()) throw new Error(`missing ${field} for capability`);
  }
  if (ids.has(row.id)) throw new Error(`duplicate capability id: ${row.id}`);
  if (!allowed.has(row.status)) throw new Error(`invalid capability status: ${row.status}`);
  ids.add(row.id);
}
await mkdir(reportDir, { recursive: true });
const counts = Object.fromEntries([...allowed].map((status) => [status, rows.filter((row) => row.status === status).length]));
const report = { generatedAt: new Date().toISOString(), matrix: matrixPath, total: rows.length, counts, rows };
await writeFile(resolve(reportDir, "capability-matrix.json"), JSON.stringify(report, null, 2) + "\n");
const csv = ["id,group,status,evidence,source,test", ...rows.map((row) => [row.id, row.group, row.status, row.evidence, row.source, row.test].map((v) => `"${String(v).replaceAll('"', '""')}"`).join(","))].join("\n") + "\n";
await writeFile(resolve(reportDir, "capability-matrix.csv"), csv);
const markdown = ["# Capability acceptance report", "", `Total discovered capabilities: **${rows.length}**`, "", "| ID | Group | Status | Evidence | Test |", "| --- | --- | --- | --- | --- |", ...rows.map((row) => `| ${row.id} | ${row.group} | ${row.status} | ${row.evidence} | \`${row.test}\` |`), ""].join("\n");
await writeFile(resolve(reportDir, "capability-matrix.md"), markdown);
const xmlEscape = (value) => String(value).replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll("\"", "&quot;");
const junit = ["<?xml version=\"1.0\" encoding=\"UTF-8\"?>", `<testsuite name=\"codexpilot-capabilities\" tests=\"${rows.length}\">`, ...rows.map((row) => row.status === "PASS" ? `  <testcase classname=\"${xmlEscape(row.group)}\" name=\"${xmlEscape(row.id)}\"/>` : `  <testcase classname=\"${xmlEscape(row.group)}\" name=\"${xmlEscape(row.id)}\"><skipped message=\"${xmlEscape(row.status)}: ${xmlEscape(row.evidence)}\"/></testcase>`), "</testsuite>", ""].join("\n");
await writeFile(resolve(reportDir, "capability-matrix.xml"), junit);
console.log(JSON.stringify({ total: rows.length, counts, reportDir }));
if (counts.FAIL > 0) process.exitCode = 1;
