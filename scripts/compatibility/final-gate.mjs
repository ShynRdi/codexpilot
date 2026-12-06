#!/usr/bin/env node
import { createHash } from "node:crypto";
import { readdir, readFile, writeFile, mkdir } from "node:fs/promises";
import { execFileSync } from "node:child_process";
import { basename, join, resolve } from "node:path";

const args = process.argv.slice(2);
const value = (name, fallback = "") => { const index = args.indexOf(name); return index >= 0 ? args[index + 1] : fallback; };
const resultsDirArg = value("--results-dir");
const artifactArg = value("--artifact");
if (!resultsDirArg || !artifactArg) throw new Error("--results-dir and --artifact are required");
const resultsDir = resolve(resultsDirArg);
const artifact = resolve(artifactArg);
const outputDir = resolve(value("--output", "compatibility-results/final"));
const definitionsPath = resolve(value("--definitions", "tests/acceptance/test-definitions.json"));

async function filesUnder(directory) {
  const entries = await readdir(directory, { withFileTypes: true });
  const files = [];
  for (const entry of entries) {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) files.push(...await filesUnder(path));
    else if (entry.name === "executable-results.json") files.push(path);
  }
  return files;
}
function sha256(bytes) { return createHash("sha256").update(bytes).digest("hex"); }

const artifactBytes = await readFile(artifact);
const artifactSha256 = sha256(artifactBytes);
const manifestPath = join(resolve(artifact, ".."), "release-manifest.json");
const manifest = JSON.parse(await readFile(manifestPath, "utf8"));
if (manifest.sha256 !== artifactSha256) throw new Error("candidate artifact does not match release manifest");
const expectedSourceCommit = manifest.commit;
const definitions = JSON.parse(await readFile(definitionsPath, "utf8"));
if (!Array.isArray(definitions) || definitions.length === 0) throw new Error("executable test definitions are empty");
const mandatoryDefinitions = definitions.filter((definition) => definition.mandatory).map((definition) => definition.id);
if (!mandatoryDefinitions.includes("binary.matrix")) throw new Error("binary.matrix must be mandatory");
const resultFiles = await filesUnder(resultsDir);
if (resultFiles.length === 0) throw new Error("no executable result reports were found");

const required = mandatoryDefinitions.filter((id) => id !== "binary.matrix");
const requiredDistributions = [
  "binary.matrix.debian-13-slim", "binary.matrix.debian-12-slim", "binary.matrix.debian-11-slim",
  "binary.matrix.ubuntu-26.04", "binary.matrix.ubuntu-24.04", "binary.matrix.ubuntu-22.04", "binary.matrix.ubuntu-20.04",
];
required.push(...requiredDistributions);
const tests = new Map();
const matrixTests = new Map();
const validateProvenance = (test, file) => {
  if (test.sourceCommit !== expectedSourceCommit) throw new Error(`stale source revision for ${test.id} in ${basename(file)}`);
  if (test.artifactSha256 !== artifactSha256) throw new Error(`artifact binding missing or mismatched for ${test.id}`);
  if (!test.runId || !test.environment || typeof test.environment !== "object") throw new Error(`provenance missing for ${test.id}`);
};
for (const file of resultFiles) {
  const report = JSON.parse(await readFile(file, "utf8"));
  if (report.artifact?.sha256 && report.artifact.sha256 !== artifactSha256) throw new Error(`artifact mismatch in ${basename(file)}`);
  for (const test of report.tests || []) {
    if (test.id === "binary.matrix") continue;
    validateProvenance(test, file);
    if (test.id.startsWith("binary.matrix.")) {
      if (matrixTests.has(test.id)) throw new Error(`duplicate binary matrix evidence result: ${test.id}`);
      matrixTests.set(test.id, test);
    } else {
      if (tests.has(test.id)) throw new Error(`duplicate mandatory evidence result: ${test.id}`);
      tests.set(test.id, test);
    }
  }
}
for (const id of required) {
  const test = id.startsWith("binary.matrix.") ? matrixTests.get(id) : tests.get(id);
  if (!test) throw new Error(`mandatory executable evidence is missing: ${id}`);
  if (test.status !== "PASS") throw new Error(`mandatory executable evidence is not PASS: ${id}=${test.status}`);
}
const distributions = requiredDistributions.map((id) => id.slice("binary.matrix.".length));
tests.set("binary.matrix", {
  id: "binary.matrix",
  status: "PASS",
  mandatory: true,
  layer: "binary",
  assertions: [`all required Linux environments passed: ${distributions.join(", ")}`],
  detail: "authoritative seven-distribution aggregation",
  startedAt: new Date().toISOString(),
  durationMs: 0,
  sourceCommit: expectedSourceCommit,
  artifactSha256,
  runId: `final-gate-${Date.now()}`,
  environment: { distributions },
});

await mkdir(outputDir, { recursive: true });
const report = {
  generatedAt: new Date().toISOString(),
  sourceCommit: expectedSourceCommit,
  artifact: { name: basename(artifact), sha256: artifactSha256 },
  requiredEnvironments: distributions,
  tests: [...tests.values()],
};
const output = join(outputDir, "executable-results.json");
await writeFile(output, JSON.stringify(report, null, 2) + "\n");
execFileSync(process.execPath, ["scripts/compatibility/render-results.mjs", "--results", output, "--report-dir", outputDir], { stdio: "inherit" });
execFileSync(process.execPath, [
  "scripts/compatibility/capability-report.mjs",
  "--matrix", "tests/acceptance/capability-matrix.json",
  "--definitions", "tests/acceptance/test-definitions.json",
  "--results", output,
  "--report-dir", join(outputDir, "capabilities"),
  "--expected-source-commit", expectedSourceCommit,
  "--expected-artifact-sha256", artifactSha256,
], { stdio: "inherit" });
console.log(JSON.stringify({ output, sourceCommit: expectedSourceCommit, artifactSha256, requiredResults: required.length, distributions }));
