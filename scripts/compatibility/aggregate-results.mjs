#!/usr/bin/env node
import { createHash } from "node:crypto";
import { readFile, writeFile, mkdir } from "node:fs/promises";
import { execFileSync } from "node:child_process";
import { basename, resolve } from "node:path";

const args = process.argv.slice(2);
const value = (name, fallback = "") => { const index = args.indexOf(name); return index >= 0 ? args[index + 1] : fallback; };
const jsonl = resolve(value("--jsonl"));
const output = resolve(value("--output", "executable-results.json"));
const artifact = value("--artifact");
if (!jsonl) throw new Error("--jsonl is required");
const generatedAt = new Date().toISOString();
const runId = process.env.CODEXPILOT_TEST_RUN_ID || process.env.GITHUB_RUN_ID || `local-${generatedAt}`;
const tests = (await readFile(jsonl, "utf8")).split("\n").filter(Boolean).map((line) => JSON.parse(line));
const allowed = new Set(["PASS", "FAIL", "BLOCKED", "SKIPPED", "NOT_TESTED", "UNSUPPORTED"]);
for (const test of tests) {
  if (!test.id || !allowed.has(test.status)) throw new Error(`invalid executable result: ${JSON.stringify(test)}`);
}
let sourceCommit = process.env.CODEXPILOT_SOURCE_COMMIT || "unknown";
try { sourceCommit = execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim(); } catch {}
let artifactRecord = null;
if (artifact) {
  const bytes = await readFile(resolve(artifact));
  artifactRecord = { name: basename(artifact), sha256: createHash("sha256").update(bytes).digest("hex") };
}
const enrichedTests = tests.map((test) => ({
  ...test,
  startedAt: test.startedAt || generatedAt,
  durationMs: Number.isFinite(test.durationMs) ? test.durationMs : 0,
  sourceCommit,
  runId,
  artifactSha256: artifactRecord?.sha256 || null,
  environment: test.environment || { layer: test.layer || "unknown" },
}));
await mkdir(resolve(output, ".."), { recursive: true });
await writeFile(output, JSON.stringify({ generatedAt, sourceCommit, runId, artifact: artifactRecord, tests: enrichedTests }, null, 2) + "\n");
console.log(JSON.stringify({ output, sourceCommit, runId, testCount: enrichedTests.length, artifact: artifactRecord }));
