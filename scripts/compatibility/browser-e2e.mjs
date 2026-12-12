#!/usr/bin/env node
import { createHash, randomBytes } from "node:crypto";
import { mkdir, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { existsSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { spawn, spawnSync } from "node:child_process";
import net from "node:net";

const args = process.argv.slice(2);
const value = (name, fallback) => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : fallback; };
const artifact = resolve(value("--artifact", ""));
const reportDir = resolve(value("--report-dir", "compatibility-results/browser-e2e"));
if (!artifact || !existsSync(artifact)) throw new Error("--artifact must identify an existing release archive");
await mkdir(reportDir, { recursive: true });

const results = [];
const started = Date.now();
let packageSourceCommit = null;
function record(id, status, assertions, detail = "") {
  results.push({ id, status, mandatory: true, layer: "packaged-browser", assertions, detail, durationMs: 0 });
}
function fail(message) { throw new Error(message); }
async function sha256(path) {
  const hash = createHash("sha256");
  hash.update(await readFile(path));
  return hash.digest("hex");
}
function exec(program, args, options = {}) {
  const result = spawnSync(program, args, { encoding: "utf8", ...options });
  if (result.status !== 0) throw new Error(`${program} failed: ${result.stderr || result.stdout || result.status}`);
  return result.stdout;
}
function wait(ms) { return new Promise((resolve) => setTimeout(resolve, ms)); }
async function waitFor(check, label, timeout = 15_000) {
  const deadline = Date.now() + timeout;
  while (Date.now() < deadline) {
    const value = await check();
    if (value) return value;
    await wait(100);
  }
  throw new Error(`timed out: ${label}`);
}

class Cdp {
  constructor(url) { this.url = new URL(url); this.socket = null; this.buffer = Buffer.alloc(0); this.frames = []; this.waiters = []; this.handshakeWaiters = []; this.nextId = 1; }
  async connect() {
    this.socket = net.createConnection(Number(this.url.port), this.url.hostname);
    this.socket.on("data", (chunk) => this.receive(chunk));
    await new Promise((resolve, reject) => { this.socket.once("connect", resolve); this.socket.once("error", reject); });
    const key = randomBytes(16).toString("base64");
    this.socket.write(`GET ${this.url.pathname}${this.url.search} HTTP/1.1\r\nHost: ${this.url.host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: ${key}\r\nSec-WebSocket-Version: 13\r\n\r\n`);
    await new Promise((resolve) => this.handshakeWaiters.push(resolve));
  }
  receive(chunk) {
    this.buffer = Buffer.concat([this.buffer, chunk]);
    if (!this.handshaken) {
      const end = this.buffer.indexOf("\r\n\r\n");
      if (end < 0) return;
      this.buffer = this.buffer.subarray(end + 4); this.handshaken = true;
      for (const resolve of this.handshakeWaiters.splice(0)) resolve();
    }
    while (this.buffer.length >= 2) {
      const first = this.buffer[0]; let length = this.buffer[1] & 127; let offset = 2;
      if (length === 126) { if (this.buffer.length < 4) return; length = this.buffer.readUInt16BE(2); offset = 4; }
      else if (length === 127) { if (this.buffer.length < 10) return; const high = this.buffer.readUInt32BE(2); const low = this.buffer.readUInt32BE(6); if (high !== 0) throw new Error("CDP frame too large"); length = low; offset = 10; }
      const masked = Boolean(this.buffer[1] & 128); if (masked) offset += 4;
      if (this.buffer.length < offset + length) return;
      const frame = this.buffer.subarray(0, offset + length);
      let payload = frame.subarray(offset, offset + length); this.buffer = this.buffer.subarray(offset + length);
      if (masked) { const mask = frame.subarray(offset - 4, offset); payload = Buffer.from(payload); for (let i = 0; i < payload.length; i++) payload[i] ^= mask[i % 4]; }
      const opcode = first & 15;
      if (opcode === 1) this.frames.push(payload.toString("utf8"));
      if (opcode === 9) this.sendFrame(payload, 10);
      this.flushWaiters();
    }
  }
  sendFrame(payload, opcode = 1) {
    const data = Buffer.isBuffer(payload) ? payload : Buffer.from(payload);
    const mask = randomBytes(4); let header;
    if (data.length < 126) header = Buffer.from([0x80 | opcode, 0x80 | data.length]);
    else if (data.length < 65_536) { header = Buffer.alloc(4); header[0] = 0x80 | opcode; header[1] = 0x80 | 126; header.writeUInt16BE(data.length, 2); }
    else { header = Buffer.alloc(10); header[0] = 0x80 | opcode; header[1] = 0x80 | 127; header.writeUInt32BE(0, 2); header.writeUInt32BE(data.length, 6); }
    const encoded = Buffer.from(data); for (let i = 0; i < encoded.length; i++) encoded[i] ^= mask[i % 4];
    this.socket.write(Buffer.concat([header, mask, encoded]));
  }
  flushWaiters() { while (this.frames.length && this.waiters.length) this.waiters.shift()(this.frames.shift()); }
  nextFrame() { if (this.frames.length) return Promise.resolve(this.frames.shift()); return new Promise((resolve) => this.waiters.push(resolve)); }
  async command(method, params = {}) {
    const id = this.nextId++; this.sendFrame(JSON.stringify({ id, method, params }));
    while (true) { const message = JSON.parse(await this.nextFrame()); if (message.id === id) { if (message.error) throw new Error(`${method}: ${message.error.message}`); return message.result; } }
  }
  close() { this.socket?.destroy(); }
}

async function main() {
  const checksumFile = join(resolve(artifact, ".."), "SHA256SUMS");
  if (!existsSync(checksumFile)) throw new Error("SHA256SUMS must be beside the release archive");
  const expected = (await readFile(checksumFile, "utf8")).trim().split(/\s+/)[0];
  const actual = await sha256(artifact);
  if (expected !== actual) throw new Error(`artifact checksum mismatch: ${actual}`);
  const tmp = `/tmp/codexpilot-browser-e2e-${process.pid}`;
  await rm(tmp, { recursive: true, force: true }); await mkdir(tmp, { recursive: true });
  exec("tar", ["-xzf", artifact, "-C", tmp]);
  const releaseRoot = (await readdir(tmp)).find((name) => name.startsWith("codexpilot-v"));
  if (!releaseRoot) throw new Error("release archive did not contain a codexpilot-v* directory");
  const packageRoot = join(tmp, releaseRoot);
  packageSourceCommit = (await readFile(join(packageRoot, "RELEASE_ID"), "utf8")).trim();
  const binary = join(packageRoot, "codexpilot");
  const socket = join(tmp, "mock.sock"); const config = join(tmp, "config.json"); const workspace = join(tmp, "workspace");
  exec("mkdir", ["-p", workspace]);
  exec("cargo", ["build", "--locked", "--bin", "compatibility_mock_daemon"]);
  const mockPath = resolve("target/debug/compatibility_mock_daemon");
  const port = 18100 + (process.pid % 500); const debugPort = port + 1; const base = `http://127.0.0.1:${port}`;
  let mock; let app; let chrome; let cdp;
  const log = { mock: "", app: "" };
  const start = async () => {
    mock = spawn(mockPath, [socket], { stdio: ["ignore", "pipe", "pipe"] });
    mock.stderr.on("data", (chunk) => { log.mock += chunk.toString(); });
    await waitFor(() => existsSync(socket), "mock daemon socket");
    app = spawn(binary, ["serve", "--bind", `127.0.0.1:${port}`, "--web-dir", join(packageRoot, "web/dist"), "--config", config], { env: { ...process.env, CODEXPILOT_SOCKET: socket, CODEXPILOT_RELEASE_ID: (await readFile(join(packageRoot, "RELEASE_ID"), "utf8")).trim(), CODEXPILOT_VAPID_SUBJECT: "mailto:acceptance@example.invalid" }, stdio: ["ignore", "pipe", "pipe"] });
    app.stderr.on("data", (chunk) => { log.app += chunk.toString(); });
    await waitFor(async () => { try { return (await fetch(`${base}/healthz`)).ok; } catch { return false; } }, "packaged health");
  };
  const stop = async (process) => { if (!process || process.exitCode !== null) return; process.kill("SIGTERM"); await wait(200); if (process.exitCode === null) process.kill("SIGKILL"); };
  try {
    await start();
    const code = await waitFor(async () => {
      try { return JSON.parse(await readFile(config, "utf8")).pairing?.code || false; } catch { return false; }
    }, "pairing code");
    const jar = join(tmp, "cookies.txt");
    exec("curl", ["--fail", "--silent", "--show-error", "-c", jar, "-H", `Origin: ${base}`, "-H", "Content-Type: application/json", "-d", JSON.stringify({ code, deviceName: "packaged-browser" }), `${base}/api/auth/pair`]);
    // curl represents HttpOnly cookies as Netscape records with this prefix.
    const cookieFields = (await readFile(jar, "utf8")).split(/\r?\n/)
      .filter((line) => line.startsWith("#HttpOnly_"))
      .map((line) => line.slice("#HttpOnly_".length).split("\t"))
      .find((fields) => fields.length === 7 && fields[5].startsWith("cp_auth"));
    const cookieName = cookieFields?.[5]; const cookie = cookieFields?.[6];
    if (!cookieName || !cookie) fail("disposable browser cookie was not created");
    chrome = spawn("/usr/bin/chromium", ["--headless=new", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage", `--remote-debugging-port=${debugPort}`, `--user-data-dir=${join(tmp, "profile")}`, "about:blank"], { stdio: ["ignore", "ignore", "ignore"] });
    const target = await waitFor(async () => { try { const list = await (await fetch(`http://127.0.0.1:${debugPort}/json/list`)).json(); return list.find((item) => item.type === "page"); } catch { return false; } }, "Chromium CDP target", 45_000);
    cdp = new Cdp(target.webSocketDebuggerUrl); await cdp.connect();
    await cdp.command("Network.enable"); await cdp.command("Page.enable"); await cdp.command("Runtime.enable");
    await cdp.command("Network.setCookie", { name: cookieName, value: cookie, url: `${base}/`, httpOnly: true, sameSite: "Strict" });
    await cdp.command("Page.navigate", { url: base });
    const evaluate = async (expression) => { const result = await cdp.command("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true }); if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description || result.exceptionDetails.text || "browser evaluation failed"); return result.result?.value; };
    const click = async (text) => evaluate(`(() => { const node = [...document.querySelectorAll('button,a')].find((item) => item.textContent?.trim().includes(${JSON.stringify(text)})); if (!node) return false; node.click(); return true; })()`);
    const openWorkflowScreen = async (label) => {
      await cdp.command("Page.reload", { ignoreCache: true });
      await waitFor(() => evaluate("Boolean(document.querySelector('.app-shell'))"), `${label} application shell`);
      await click("More");
      await waitFor(() => evaluate("Boolean(document.querySelector('.more-card'))"), `${label} More screen`);
      await click("Workflows");
      await waitFor(() => evaluate("Boolean(document.querySelector('.workflow-list-item'))"), `${label} workflow screen`);
    };
    const browserFetch = async (path, options = {}) => evaluate(`(async()=>{const response=await fetch(${JSON.stringify(path)},${JSON.stringify(options)});const text=await response.text();let body=null;try{body=JSON.parse(text)}catch{}return {status:response.status,body}})()`);
    const getExecution = async (id) => {
      const response = await browserFetch("/api/productivity/executions");
      if (response.status !== 200) fail(`workflow execution read failed: ${response.status}`);
      return response.body.find((row) => row.id === id);
    };
    const postJson = async (path, body) => browserFetch(path, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
    const putJson = async (path, body) => browserFetch(path, { method: "PUT", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
    await waitFor(() => evaluate("Boolean(document.querySelector('.app-shell'))"), "authenticated application shell");
    await waitFor(() => evaluate("document.body.innerText.includes('Compatibility thread')"), "initial packaged API data");
    const shell = await evaluate("({shell:Boolean(document.querySelector('.app-shell')),paired:document.body.innerText.includes('Your sessions'),api:document.body.innerText.includes('Compatibility thread'),noObject:!document.body.innerText.includes('[object Object]')})");
    if (!shell.shell || !shell.paired || !shell.api || !shell.noObject) fail(`packaged shell assertions failed: ${JSON.stringify(shell)}`);
    record("browser.packaged", "PASS", ["authenticated shell", "real packaged API data", "no object-to-string defect"]);
    await click("More"); await waitFor(() => evaluate("Boolean(document.querySelector('.more-card'))"), "More screen");
    await click("Workflows"); await waitFor(() => evaluate("Boolean(document.querySelector('.workflow-list-item'))"), "workflow list");
    const workflow = await evaluate("({title:document.body.innerText.includes('Feature development'),steps:document.querySelectorAll('.workflow-step').length})");
    if (!workflow.title || workflow.steps < 1) fail(`workflow discovery failed: ${JSON.stringify(workflow)}`);
    if (!await click("Start execution")) fail("Start execution control missing");
    const execution = await waitFor(async () => { const rows = await evaluate("(async()=>await (await fetch('/api/productivity/executions')).json())()"); return rows.find((row) => row.workflowId === "builtin-workflow-feature"); }, "workflow execution persistence");
    const stepCount = execution.snapshot?.steps?.length || workflow.steps;
    let restartEvidence;
    for (let index = 0; index < stepCount; index++) {
      await waitFor(() => evaluate(`(() => { const row=[...document.querySelectorAll('.workflow-step')][${index}]; const button=[...row?.querySelectorAll('button') || []].find((item)=>item.textContent.includes('Execute')); return Boolean(button && !button.disabled); })()`), `workflow step ${index} ready`);
      if (!await evaluate(`(() => { const row=[...document.querySelectorAll('.workflow-step')][${index}]; const button=[...row.querySelectorAll('button')].find((item)=>item.textContent.includes('Execute')); if(!button)return false; button.click(); return true; })()`)) fail(`workflow step ${index} execute control failed`);
      const running = await waitFor(async () => { const rows = await evaluate("(async()=>await (await fetch('/api/productivity/executions')).json())()"); const row = rows.find((item) => item.id === execution.id); return row && (row.currentStep > index || ["running", "awaiting-operator", "completed"].includes(row.status)) ? row : false; }, `workflow step ${index} request`);
      if (!["running", "awaiting-operator", "completed"].includes(running.status) && running.currentStep <= index) fail(`workflow step ${index} did not enter a supported execution state: ${running.status}`);
      const completed = await waitFor(async () => { const rows = await evaluate("(async()=>await (await fetch('/api/productivity/executions')).json())()"); const row = rows.find((item) => item.id === execution.id); return row && (row.currentStep > index || ["awaiting-operator", "completed"].includes(row.status)) ? row : false; }, `workflow step ${index} native completion`);
      if (!["awaiting-operator", "ready", "completed"].includes(completed.status)) fail(`workflow step ${index} did not reconcile native completion`);
      if (completed.status === "awaiting-operator") {
        // Native completion is reconciled by the backend event path. Reload the
        // workflow screen before asserting the operator control so this check
        // never relies on stale React state.
        await openWorkflowScreen(`workflow step ${index} checkpoint`);
        await waitFor(() => evaluate(`Boolean([...document.querySelectorAll('.workflow-step')][${index}]?.textContent?.includes('Confirm'))`), `workflow step ${index} confirmation`);
        if (!await evaluate(`(() => { const row=[...document.querySelectorAll('.workflow-step')][${index}]; const button=[...row.querySelectorAll('button')].find((item)=>item.textContent.includes('Confirm')); if(!button)return false; button.click(); return true; })()`)) fail(`workflow step ${index} confirmation control missing`);
      }
      try {
        await waitFor(async () => { const rows = await evaluate("(async()=>await (await fetch('/api/productivity/executions')).json())()"); const row = rows.find((item) => item.id === execution.id); return row?.currentStep > index || row?.status === "completed"; }, `workflow step ${index} checkpoint persistence`);
      } catch {
        const rows = await evaluate("(async()=>await (await fetch('/api/productivity/executions')).json())()");
        const row = rows.find((item) => item.id === execution.id);
        fail(`workflow step ${index} checkpoint did not persist: ${JSON.stringify({status: row?.status, currentStep: row?.currentStep})}`);
      }
      if (index === 0 && stepCount > 1) {
        const beforeRestart = await getExecution(execution.id);
        const firstCheckpoint = beforeRestart?.checkpoints?.find((checkpoint) => checkpoint.stepId === execution.snapshot.steps[0].id);
        if (beforeRestart?.currentStep !== 1 || beforeRestart.status !== "ready" || beforeRestart.threadId !== "thread-test" || firstCheckpoint?.status !== "completed" || !firstCheckpoint.turnId) {
          fail(`workflow checkpoint was not durable before restart: ${JSON.stringify({status: beforeRestart?.status, currentStep: beforeRestart?.currentStep, threadId: beforeRestart?.threadId, checkpoint: firstCheckpoint})}`);
        }
        await stop(app); await stop(mock); await start();
        restartEvidence = await waitFor(async () => {
          const row = await getExecution(execution.id);
          const checkpoint = row?.checkpoints?.find((item) => item.stepId === execution.snapshot.steps[0].id);
          return row && row.currentStep === 1 && row.status === "ready" && row.threadId === "thread-test" && checkpoint?.status === "completed" && checkpoint.turnId ? { row, checkpoint } : false;
        }, "workflow restart persistence");
      }
      await cdp.command("Page.reload", { ignoreCache: true });
      await waitFor(() => evaluate("Boolean(document.querySelector('.app-shell'))"), `workflow step ${index} browser reconciliation`);
      await click("More");
      await waitFor(() => evaluate("Boolean(document.querySelector('.more-card'))"), `workflow step ${index} More screen`);
      await click("Workflows");
      await waitFor(() => evaluate("Boolean(document.querySelector('.workflow-list-item'))"), `workflow step ${index} workflow screen`);
    }
    const final = await evaluate("(async()=>{const rows=await (await fetch('/api/productivity/executions')).json();return rows[0]})()");
    if (final.status !== "completed") fail(`workflow did not finish: ${final.status}`);
    await cdp.command("Page.reload", { ignoreCache: true });
    await waitFor(() => evaluate("Boolean(document.querySelector('.app-shell'))"), "workflow final browser reload");
    await click("More");
    await waitFor(() => evaluate("Boolean(document.querySelector('.more-card'))"), "workflow final More screen");
    await click("Workflows");
    await waitFor(() => evaluate("Boolean(document.querySelector('.workflow-list-item'))"), "workflow final screen");
    await waitFor(() => evaluate("document.body.innerText.includes('completed')"), "workflow after browser reload");
    record("workflow.packaged", "PASS", ["workflow discovery", "manual step dispatch", "native event reconciliation", "operator checkpoints", "completion", "browser reload persistence"]);
    const methods = log.mock.split("\n").filter(Boolean);
    const turnStarts = methods.filter((method) => method === "mock_request_method=turn/start").length;
    if (turnStarts !== stepCount) fail(`native turn/start count mismatch: expected ${stepCount}, observed ${turnStarts}`);
    record("browser.workflow-native-request", "PASS", ["mock daemon observed one turn/start per workflow step", "packaged backend emitted exact-thread native requests"]);
    if (!restartEvidence) fail("workflow restart persistence was not exercised");
    record("workflow.restart-recovery", "PASS", ["unfinished workflow survived backend restart", "currentStep and status restored", "checkpoint turn identity restored", "exact thread binding restored", "remaining steps completed without duplicate dispatch"]);
    const duplicate = await postJson(`/api/productivity/executions/${encodeURIComponent(execution.id)}/steps/${stepCount - 1}/execute`, {});
    if (duplicate.status < 400 || (await getExecution(execution.id)).status !== "completed") fail(`duplicate step execution was not rejected: ${duplicate.status}`);
    const stale = await postJson(`/api/productivity/executions/${encodeURIComponent(execution.id)}/steps/0/execute`, {});
    if (stale.status < 400) fail(`stale step execution was not rejected: ${stale.status}`);
    const wrongBinding = await postJson("/api/productivity/workflows/builtin-workflow-feature/executions", { threadId: "wrong-thread", workspace: "/tmp/codexpilot-compat-workspace" });
    if (wrongBinding.status < 400) fail(`incorrect thread binding was accepted: ${wrongBinding.status}`);
    const invalidCheckpoint = await putJson(`/api/productivity/executions/${encodeURIComponent(execution.id)}/steps/0`, { status: "completed", note: "invalid duplicate confirmation" });
    if (invalidCheckpoint.status < 400) fail(`invalid checkpoint confirmation was accepted: ${invalidCheckpoint.status}`);
    const negativeResults = [];
    for (const scenario of ["FAIL_NATIVE", "UNCERTAIN_NATIVE", "DISCONNECT_NATIVE"]) {
      const workflowResponse = await postJson("/api/productivity/workflows", { name: `Acceptance ${scenario}`, description: "Disposable negative workflow", steps: [{ title: scenario, instructions: scenario, checkpoint: true }] });
      if (workflowResponse.status !== 200) fail(`${scenario} workflow creation failed: ${workflowResponse.status}`);
      const workflowId = workflowResponse.body.id;
      const executionResponse = await postJson(`/api/productivity/workflows/${encodeURIComponent(workflowId)}/executions`, { threadId: "thread-test", workspace: "/tmp/codexpilot-compat-workspace" });
      if (executionResponse.status !== 200) fail(`${scenario} workflow execution creation failed: ${executionResponse.status}`);
      const negativeExecution = executionResponse.body;
      const dispatch = await postJson(`/api/productivity/executions/${encodeURIComponent(negativeExecution.id)}/steps/0/execute`, {});
      const expectedDispatchFailure = scenario === "UNCERTAIN_NATIVE" ? dispatch.status >= 400 : dispatch.status === 200;
      if (!expectedDispatchFailure) fail(`${scenario} dispatch had unexpected status: ${dispatch.status}`);
      const observed = await waitFor(async () => {
        const row = await getExecution(negativeExecution.id);
        return row && (scenario === "FAIL_NATIVE" ? row.status === "failed" : scenario === "UNCERTAIN_NATIVE" ? row.status === "uncertain" : ["running", "uncertain", "interrupted"].includes(row.status)) ? row : false;
      }, `${scenario} workflow state`);
      const duplicateNegative = await postJson(`/api/productivity/executions/${encodeURIComponent(negativeExecution.id)}/steps/0/execute`, {});
      if (duplicateNegative.status < 400) fail(`${scenario} duplicate dispatch was accepted: ${duplicateNegative.status}`);
      negativeResults.push({ scenario, status: observed.status, duplicateRejected: duplicateNegative.status >= 400 });
    }
    record("workflow.negative-scenarios", "PASS", ["duplicate and stale step rejection", "incorrect thread binding rejection", "invalid checkpoint rejection", ...negativeResults.map((result) => `${result.scenario}=${result.status}`), "duplicate negative dispatch rejection"]);
  } finally {
    cdp?.close(); await stop(chrome); await stop(app); await stop(mock); await rm(tmp, { recursive: true, force: true });
  }
  for (const result of results) result.durationMs = Date.now() - started;
  await writeFile(join(reportDir, "browser-e2e-results.json"), JSON.stringify({ tests: results, artifact: { name: basename(artifact), sha256: actual }, sourceCommit: packageSourceCommit }, null, 2) + "\n");
  console.log(JSON.stringify({ tests: results, artifactSha256: actual }));
}

try { await main(); } catch (error) {
  const detail = error instanceof Error ? error.message : String(error);
  const id = results.some((result) => result.id === "browser.packaged") ? "workflow.packaged" : "browser.packaged";
  const result = { id, status: "FAIL", mandatory: true, layer: "packaged-browser", assertions: [], detail, durationMs: 0 };
  const existing = results.findIndex((item) => item.id === id);
  if (existing >= 0) results[existing] = result; else results.push(result);
  await writeFile(join(reportDir, "browser-e2e-results.json"), JSON.stringify({ tests: results, artifact: { name: basename(artifact) }, sourceCommit: packageSourceCommit }, null, 2) + "\n");
  console.error(detail); process.exitCode = 1;
}
