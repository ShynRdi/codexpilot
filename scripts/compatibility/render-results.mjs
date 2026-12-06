#!/usr/bin/env node
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";

const args = process.argv.slice(2);
const value = (name, fallback = "") => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : fallback; };
const results = JSON.parse(await readFile(resolve(value("--results")), "utf8"));
const reportDir = resolve(value("--report-dir", "compatibility-results"));
await mkdir(reportDir, { recursive: true });
const tests = results.tests || [];
const csvEscape = (value) => `"${String(value ?? "").replaceAll('"', '""')}"`;
await writeFile(resolve(reportDir, "summary.csv"), [
  "id,scope,distribution,image,status,mandatory,detail,durationMs,startedAt",
  ...tests.map((test) => [test.id, test.scope, test.distribution, test.image, test.status, test.mandatory, test.detail, test.durationMs, test.startedAt].map(csvEscape).join(",")),
  "",
].join("\n"));
await writeFile(resolve(reportDir, "report.md"), [
  "# Executable compatibility report", "", `Source commit: **${results.sourceCommit || "unknown"}**`, `Artifact SHA-256: **${results.artifact?.sha256 || "unknown"}**`, "",
  "| Test | Status | Mandatory | Environment | Detail |", "| --- | --- | --- | --- | --- |",
  ...tests.map((test) => `| ${test.id} | ${test.status} | ${test.mandatory ? "yes" : "no"} | ${test.distribution || test.layer || ""} | ${String(test.detail || "").replaceAll("|", "\\|")} |`), "",
].join("\n"));
const esc = (value) => String(value ?? "").replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll('"', "&quot;");
const junit = ["<?xml version=\"1.0\" encoding=\"UTF-8\"?>", `<testsuite name=\"codexpilot-executable-acceptance\" tests=\"${tests.length}\">`];
for (const test of tests) {
  const prefix = `  <testcase classname=\"${esc(test.scope || test.layer)}\" name=\"${esc(test.id)}\"`;
  if (test.status === "PASS") junit.push(`${prefix}/>`);
  else if (test.status === "FAIL") junit.push(`${prefix}><failure message=\"${esc(test.detail || "failed")}\">${esc(test.detail || "failed")}</failure></testcase>`);
  else junit.push(`${prefix}><skipped message=\"${esc(test.status)}\"/></testcase>`);
}
junit.push("</testsuite>", "");
await writeFile(resolve(reportDir, "junit.xml"), junit.join("\n"));
