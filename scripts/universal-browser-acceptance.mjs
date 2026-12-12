#!/usr/bin/env node
/* Disposable real-backend browser acceptance. It uses only the compiled
 * CodexPilot binary, the executable ACP fixture and Chromium CDP. */
import { createHash, randomBytes, X509Certificate } from "node:crypto";
import { request } from "node:https";
import { mkdtemp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { existsSync } from "node:fs";
import { join, resolve } from "node:path";
import { execFileSync, spawn } from "node:child_process";
import net from "node:net";

const root = resolve(process.cwd());
const binary = resolve(process.env.CODEXPILOT_BINARY || "target/debug/codexpilot");
const fixture = resolve(process.env.CODEXPILOT_ACP_FIXTURE || "target/debug/acp_fixture_agent");
const chromium = process.env.CODEXPILOT_CHROMIUM || "/usr/bin/chromium";
if (!existsSync(binary) || !existsSync(fixture) || !existsSync(chromium)) throw new Error("Build the backend, ACP fixture and Chromium before running acceptance");

class Cdp {
  constructor(url) { this.url = new URL(url); this.socket = null; this.buffer = Buffer.alloc(0); this.frames = []; this.waiters = []; this.handshake = []; this.id = 1; }
  async connect() {
    this.socket = net.createConnection(Number(this.url.port), this.url.hostname);
    this.socket.on("data", (chunk) => this.receive(chunk));
    await new Promise((resolve, reject) => { this.socket.once("connect", resolve); this.socket.once("error", reject); });
    const key = randomBytes(16).toString("base64");
    this.socket.write(`GET ${this.url.pathname}${this.url.search} HTTP/1.1\r\nHost: ${this.url.host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: ${key}\r\nSec-WebSocket-Version: 13\r\n\r\n`);
    await new Promise((resolve) => this.handshake.push(resolve));
  }
  receive(chunk) {
    this.buffer = Buffer.concat([this.buffer, chunk]);
    if (!this.ready) { const end = this.buffer.indexOf("\r\n\r\n"); if (end < 0) return; this.buffer = this.buffer.subarray(end + 4); this.ready = true; this.handshake.splice(0).forEach((resolve) => resolve()); }
    while (this.buffer.length >= 2) {
      const first = this.buffer[0]; let length = this.buffer[1] & 127; let offset = 2;
      if (length === 126) { if (this.buffer.length < 4) return; length = this.buffer.readUInt16BE(2); offset = 4; }
      else if (length === 127) { if (this.buffer.length < 10) return; length = this.buffer.readUInt32BE(6); offset = 10; }
      if (this.buffer.length < offset + length) return;
      const frame = this.buffer.subarray(0, offset + length); this.buffer = this.buffer.subarray(offset + length);
      if ((first & 15) === 1) this.frames.push(frame.subarray(offset, offset + length).toString());
      this.flush();
    }
  }
  send(value) { const data = Buffer.from(value); const mask = randomBytes(4); let header; if (data.length < 126) header = Buffer.from([0x81, 0x80 | data.length]); else { header = Buffer.alloc(4); header[0] = 0x81; header[1] = 0x80 | 126; header.writeUInt16BE(data.length, 2); } const body = Buffer.from(data); for (let i = 0; i < body.length; i++) body[i] ^= mask[i % 4]; this.socket.write(Buffer.concat([header, mask, body])); }
  flush() { while (this.frames.length && this.waiters.length) this.waiters.shift()(this.frames.shift()); }
  next() { return this.frames.length ? Promise.resolve(this.frames.shift()) : new Promise((resolve) => this.waiters.push(resolve)); }
  async command(method, params = {}) { const id = this.id++; this.send(JSON.stringify({ id, method, params })); while (true) { const message = JSON.parse(await this.next()); if (message.id === id) { if (message.error) throw new Error(message.error.message); return message.result; } } }
  close() { this.socket?.destroy(); }
}

const waitFor = async (check, label, timeoutMs = 15_000) => { const deadline = Date.now() + timeoutMs; while (Date.now() < deadline) { const result = await check(); if (result) return result; await new Promise((resolve) => setTimeout(resolve, 100)); } throw new Error(`timed out: ${label}`); };
const terminate = async (child) => { if (!child || child.exitCode !== null) return; child.kill("SIGTERM"); await new Promise((resolve) => setTimeout(resolve, 250)); if (child.exitCode === null) child.kill("SIGKILL"); };
const evaluate = (cdp, expression) => cdp.command("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true }).then((result) => { if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description || "browser evaluation failed"); return result.result?.value; });

const directory = await mkdtemp("/tmp/codexpilot-real-browser-");
const reportDir = resolve(process.env.CODEXPILOT_BROWSER_REPORT || "/tmp/codexpilot-real-browser-evidence");
await mkdir(reportDir, { recursive: true });
const workspace = join(directory, "workspace"); const config = join(directory, "config.json"); const socket = join(directory, "codexpilot-management.sock"); const webDir = resolve(process.env.CODEXPILOT_WEB_DIR || "web/dist");
await mkdir(workspace); await writeFile(join(directory, "agents.json"), JSON.stringify({ schemaVersion: 1, providers: [{ providerId: "custom-acp", instanceId: "fixture-acp", displayName: "Deterministic ACP fixture", executable: fixture, args: [], enabled: true, protocol: "acp", workspaceRoots: [workspace] }] }, null, 2));
const port = 19000 + (process.pid % 500); const debugPort = port + 1; const secondDebugPort = port + 2; const base = `https://127.0.0.1:${port}`;
const cert = join(directory, "fixture.pem");
const key = join(directory, "fixture.key");
const tlsFetch = (path, options = {}) => new Promise((resolve, reject) => {
  const req = request(base + path, { ...options, ca: certificate, timeout: 5000 }, (response) => {
    response.resume();
    response.on("end", () => resolve(response));
  });
  req.on("timeout", () => req.destroy(new Error("HTTPS fixture timeout")));
  req.on("error", reject);
  req.end(options.body);
});
let certificate;
let server; let chrome; let chromeSecond; let cdp; let cdpSecond; let serverLog = "";
const start = async () => { server = spawn(binary, ["--socket", join(directory, "no-codex.sock"), "serve", "--bind", `127.0.0.1:${port}`, "--web-dir", webDir, "--config", config, "--tls-cert", cert, "--tls-key", key], { stdio: ["ignore", "pipe", "pipe"] }); server.stderr?.on("data", (chunk) => { serverLog += chunk.toString(); }); await waitFor(async () => { try { return (await tlsFetch("/healthz")).statusCode === 200; } catch { return false; } }, "backend TLS health", 15_000).catch((error) => { throw new Error(`${error.message}: ${serverLog}`); }); };
const pairCode = async () => await new Promise((resolve, reject) => { const client = net.createConnection(socket); let data = ""; client.on("connect", () => client.write('{"method":"pairing.get"}\n')); client.on("data", (chunk) => { data += chunk; }); client.on("end", () => { try { resolve(JSON.parse(data).code); } catch (error) { reject(error); } }); client.on("error", reject); });
try {
  execFileSync("openssl", ["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
    "-subj", "/CN=127.0.0.1", "-addext", "subjectAltName=IP:127.0.0.1",
    "-keyout", key, "-out", cert], { stdio: "ignore" });
  certificate = await readFile(cert);
  const pin = createHash("sha256").update(new X509Certificate(certificate).publicKey.export({ type: "spki", format: "der" })).digest("base64");
  const browserFlags = ["--headless=new", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage", `--ignore-certificate-errors-spki-list=${pin}`];
  await start();
  const code = await waitFor(async () => { try { return await pairCode(); } catch { return false; } }, "pairing code");
  const body = JSON.stringify({ code, deviceName: "real-browser-fixture" });
  const paired = await tlsFetch("/api/auth/pair", { method: "POST", headers: { Origin: base, "Content-Type": "application/json", "Content-Length": Buffer.byteLength(body) }, body });
  if (paired.statusCode !== 200) throw new Error(`pairing failed: ${paired.statusCode}`);
  const setCookie = paired.headers["set-cookie"]?.[0];
  if (!setCookie?.includes("Secure")) throw new Error("secure pairing cookie missing");
  const cookiePair = setCookie.split(";")[0]; const cookieParts = cookiePair.split("="); const cookieName = cookieParts.shift(); const cookie = cookieParts.join("=");
  chrome = spawn(chromium, [...browserFlags, `--remote-debugging-port=${debugPort}`, `--user-data-dir=${join(directory, "profile")}`, "about:blank"], { stdio: "ignore" });
  const target = await waitFor(async () => { try { const list = await (await fetch(`http://127.0.0.1:${debugPort}/json/list`)).json(); return list.find((item) => item.type === "page"); } catch { return false; } }, "Chromium target");
  cdp = new Cdp(target.webSocketDebuggerUrl); await cdp.connect(); await cdp.command("Network.enable"); await cdp.command("Page.enable"); await cdp.command("Runtime.enable"); await cdp.command("Network.setCookie", { name: cookieName, value: cookie, url: `${base}/`, httpOnly: true, secure: true, sameSite: "Strict" }); await cdp.command("Page.navigate", { url: base });
  await waitFor(() => evaluate(cdp, "Boolean(document.querySelector('.app-shell'))"), "authenticated frontend");
  const capture = async (name) => { const shot = await cdp.command("Page.captureScreenshot", { format: "png" }); await writeFile(join(reportDir, `${name}.png`), Buffer.from(shot.data, "base64")); };
  await capture("home-dark");
  await evaluate(cdp, "document.querySelector('.new-session-button')?.click(); true"); await waitFor(() => evaluate(cdp, "Boolean(document.querySelector('.modal-card'))"), "new session modal");
  await capture("new-session-dark"); await evaluate(cdp, "document.documentElement.dataset.theme='light'; true"); await capture("new-session-light"); await evaluate(cdp, "document.documentElement.dataset.theme='dark'; document.querySelector('.modal-close')?.click(); true");
  await evaluate(cdp, `fetch('/api/v2/sessions', {method:'POST', headers:{'Content-Type':'application/json'}, body:JSON.stringify({instanceId:'fixture-acp', workspace:${JSON.stringify(workspace)}, clientRequestId:'real-browser-session-a'})}).then(r=>{if(!r.ok)throw new Error(r.status);return r.json()})`);
  await waitFor(() => evaluate(cdp, "document.body.innerText.includes('Deterministic ACP fixture')"), "Home rediscovery");
  await capture("home-with-session-dark");
  await evaluate(cdp, "(() => { const item=[...document.querySelectorAll('button')].find((node)=>node.textContent.includes('Deterministic ACP fixture')); if(!item)return false; item.click(); return true; })()");
  await waitFor(() => evaluate(cdp, "Boolean(document.querySelector('.conversation-screen'))"), "conversation screen");
  await capture("conversation-dark");
  const session = await evaluate(cdp, "fetch('/api/v2/sessions').then(r=>r.json()).then(data=>data.items[0])");
  const snapshot = () => evaluate(cdp, `fetch('/api/v2/sessions/${session.id}/snapshot').then(r=>r.json())`);
  const openSession = async () => {
    await waitFor(() => evaluate(cdp, "[...document.querySelectorAll('button')].some(node=>node.textContent.includes('Deterministic ACP fixture'))"), "session rediscovery");
    await evaluate(cdp, "[...document.querySelectorAll('button')].find(node=>node.textContent.includes('Deterministic ACP fixture')).click(); true");
    await waitFor(() => evaluate(cdp, "Boolean(document.querySelector('.conversation-screen'))"), "conversation reopens");
  };
  const reloadSession = async () => {
    await cdp.command("Page.navigate", { url: base });
    await openSession();
  };
  const send = async (text) => {
    await evaluate(cdp, `(() => {
      const input = document.querySelector('textarea[aria-label="Message agent"]');
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(input, ${JSON.stringify(text)});
      input.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    await waitFor(() => evaluate(cdp, "Boolean(document.querySelector('.composer .send-button:enabled'))"), "Send enabled");
    await evaluate(cdp, "document.querySelector('.composer .send-button').click(); true");
  };
  const finishPrompt = async (expectedCount) => {
    await waitFor(() => evaluate(cdp, "Boolean(document.querySelector('.approval-card button:not(:disabled)'))"), "new permission");
    await evaluate(cdp, "[...document.querySelectorAll('.approval-card button:enabled')].find(node=>node.textContent.includes('Reject')).click(); true");
    await waitFor(async () => {
      const result = await snapshot();
      return result.latestTurn?.state === "completed" &&
        result.messages.filter(message => JSON.stringify(message).includes("fixture-stream")).length === expectedCount;
    }, "persisted reply and completed turn");
  };
  await evaluate(cdp, `fetch('/api/v2/sessions/${session.id}/turns', {method:'POST', headers:{'Content-Type':'application/json'}, body:JSON.stringify({clientRequestId:'real-browser-turn-a',text:'real browser fixture prompt',attachments:[]})}).then(r=>{if(r.status!==202)throw new Error(r.status);return r.json()})`);
  await waitFor(() => evaluate(cdp, "Boolean(document.querySelector('.approval-card'))"), "permission card");
  await evaluate(cdp, "document.querySelector('.approval-card')?.scrollIntoView({block:'center'}); true");
  await capture("approval-dark"); await evaluate(cdp, "document.documentElement.dataset.theme='light'; true"); await capture("approval-light"); await evaluate(cdp, "document.documentElement.dataset.theme='dark'; true");
  await evaluate(cdp, "(() => { const item=[...document.querySelectorAll('.approval-card button')].find((node)=>node.textContent.includes('Reject')); if(!item)return false; item.click(); return true; })()");
  await waitFor(() => evaluate(cdp, "document.body.innerText.includes('fixture-stream')"), "fixture stream"); await capture("conversation-stream-dark"); await evaluate(cdp, "document.documentElement.dataset.theme='light'; true"); await capture("conversation-light"); await evaluate(cdp, "document.documentElement.dataset.theme='dark'; true");
  await waitFor(async () => (await snapshot()).latestTurn?.state === "completed", "initial turn completion");
  await send("long-running");
  await cdp.command("Emulation.setDeviceMetricsOverride", { width: 1280, height: 900, deviceScaleFactor: 1, mobile: false });
  await waitFor(() => evaluate(cdp, "Boolean(document.querySelector('button[aria-label=\"Stop active turn\"]'))"), "desktop Stop control");
  await capture("stop-desktop-dark");
  await reloadSession();
  await cdp.command("Emulation.setDeviceMetricsOverride", { width: 390, height: 844, deviceScaleFactor: 1, mobile: true });
  await waitFor(() => evaluate(cdp, "Boolean(document.querySelector('button[aria-label=\"Stop active turn\"]'))"), "mobile Stop control");
  await capture("stop-mobile-dark");
  await evaluate(cdp, "document.querySelector('button[aria-label=\"Stop active turn\"]')?.click(); true");
  await waitFor(() => evaluate(cdp, "document.querySelector('.conversation-status')?.textContent.includes('Turn cancelled')"), "terminal cancellation event");
  if ((await snapshot()).latestTurn?.state !== "cancelled") throw new Error("cancelled turn was not persisted");
  await cdp.command("Emulation.clearDeviceMetricsOverride");
  await send("prompt after confirmed cancellation");
  await finishPrompt(2);
  for (const [prompt, expected] of [["auth-error", "Authenticate with the provider"], ["rate-limit", "Retry after 7 seconds"], ["failed-turn", "fixture provider failed this turn"]]) {
    await send(prompt);
    await waitFor(() => evaluate(cdp, `document.querySelector('.conversation-status')?.textContent.includes(${JSON.stringify(expected)})`), prompt);
    await reloadSession();
    await waitFor(() => evaluate(cdp, `document.querySelector('.conversation-status')?.textContent.includes(${JSON.stringify(expected)})`), `${prompt} after refresh`);
  }
  const before = await snapshot();
  await terminate(server);
  await start();
  await reloadSession();
  await waitFor(() => evaluate(cdp, "document.querySelector('.connection-indicator')?.textContent.includes('Unavailable')"), "unavailable state after restart");
  const stored = await snapshot();
  if (stored.runtimeAvailable || JSON.stringify(stored.messages) !== JSON.stringify(before.messages)) throw new Error("restart lost history or marked runtime ready");
  await send("explicit follow-up after restart");
  await finishPrompt(3);
  const after = await snapshot();
  for (const key of ["id", "providerId", "instanceId", "nativeSessionId", "workspace"]) {
    if (after.session[key] !== before.session[key]) throw new Error(`resume changed ${key}`);
  }
  if (after.messages.length !== before.messages.length + 2 ||
      JSON.stringify(after.messages.slice(0, before.messages.length)) !== JSON.stringify(before.messages) ||
      await evaluate(cdp, "fetch('/api/v2/sessions').then(r=>r.json()).then(data=>data.items.length)") !== 1) {
    throw new Error("resume duplicated a session or replayed a prompt");
  }
  await waitFor(() => evaluate(cdp, "document.querySelector('.context-line')?.textContent.includes('Model: fixture-model')"), "negotiated model after recovery");
  await evaluate(cdp, "document.querySelector('.back-button')?.click(); true"); await waitFor(() => evaluate(cdp, "document.body.innerText.includes('Deterministic ACP fixture')"), "return Home");
  await evaluate(cdp, "document.documentElement.dataset.theme='light'; true"); await capture("home-light"); await cdp.command("Page.reload", { ignoreCache: true }); await waitFor(() => evaluate(cdp, "document.body.innerText.includes('Deterministic ACP fixture')"), "reload rediscovery");
  const pairing = await evaluate(cdp, "fetch('/api/auth/pairing', {method:'POST', headers:{'Content-Type':'application/json'}, body:'{}'}).then(async response => ({status:response.status, body:await response.json()}))");
  if (pairing.status !== 200 || !pairing.body?.pairingCode) throw new Error(`additional pairing failed: ${JSON.stringify(pairing)}`);
  chromeSecond = spawn(chromium, [...browserFlags, `--remote-debugging-port=${secondDebugPort}`, `--user-data-dir=${join(directory, "profile-second")}`, "about:blank"], { stdio: "ignore" });
  const secondTarget = await waitFor(async () => { try { const list = await (await fetch(`http://127.0.0.1:${secondDebugPort}/json/list`)).json(); return list.find((item) => item.type === "page"); } catch { return false; } }, "second Chromium target");
  cdpSecond = new Cdp(secondTarget.webSocketDebuggerUrl); await cdpSecond.connect(); await cdpSecond.command("Network.enable"); await cdpSecond.command("Page.enable"); await cdpSecond.command("Runtime.enable"); await cdpSecond.command("Page.navigate", { url: base });
  await waitFor(() => evaluate(cdpSecond, "Boolean(document.querySelector('.pair-screen'))"), "second device pairing screen");
  const secondCode = JSON.stringify(String(pairing.body.pairingCode));
  await evaluate(cdpSecond, `(async () => { const input=document.querySelector('#pair-code'); if(!input)return false; const setter=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set; setter.call(input,${secondCode}); input.dispatchEvent(new Event('input',{bubbles:true})); input.dispatchEvent(new Event('change',{bubbles:true})); await new Promise(resolve=>setTimeout(resolve,50)); input.form?.requestSubmit(); return true; })()`);
  await waitFor(() => evaluate(cdpSecond, "Boolean(document.querySelector('.app-shell'))"), "second authenticated frontend");
  const secondAgents = await evaluate(cdpSecond, "fetch('/api/v2/agents').then(async response => ({status:response.status, body:await response.json()}))");
  if (secondAgents.status !== 200) throw new Error(`second device agent access failed: ${JSON.stringify(secondAgents)}`);
  await cdpSecond.command("Page.reload", { ignoreCache: true }); await waitFor(() => evaluate(cdpSecond, "Boolean(document.querySelector('.app-shell'))"), "second device refresh authentication");
  const otherDevice = await evaluate(cdp, "fetch('/api/auth/devices').then(response=>response.json()).then(data=>data.devices.find(device=>!device.current))");
  if (!otherDevice?.id) throw new Error("second device was not listed");
  const revoked = await evaluate(cdp, `fetch('/api/auth/devices/${otherDevice.id}', {method:'DELETE'}).then(async response => ({status:response.status, body:await response.json()}))`);
  if (revoked.status !== 200) throw new Error(`second device revoke failed: ${JSON.stringify(revoked)}`);
  await evaluate(cdpSecond, "document.querySelector('.new-session-button')?.click(); true");
  await waitFor(() => evaluate(cdpSecond, "Boolean(document.querySelector('.pair-screen'))"), "revoked second device returns to pairing");
  const firstAfterRevoke = await evaluate(cdp, "fetch('/api/v2/agents').then(response=>response.status)");
  if (firstAfterRevoke !== 200) throw new Error(`first device lost access after second revoke: ${firstAfterRevoke}`);
  console.log(JSON.stringify({ status: "PASS", multiDevice: "first and second device pair/refresh/revoke isolation verified", cancellation: "desktop and iPhone-sized Stop controls verified", screenshots: ["home-dark.png", "new-session-dark.png", "new-session-light.png", "conversation-dark.png", "approval-dark.png", "approval-light.png", "conversation-light.png", "home-light.png", "stop-desktop-dark.png", "stop-mobile-dark.png"].map((name) => join(reportDir, name)), workspace, sessionId: session.id }));
} finally { cdpSecond?.close(); cdp?.close(); await terminate(chromeSecond); await terminate(chrome); await terminate(server); await rm(directory, { recursive: true, force: true }); }
