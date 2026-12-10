#!/usr/bin/env node
/* Disposable real-backend browser acceptance. It uses only the compiled
 * CodexPilot binary, the executable ACP fixture and Chromium CDP. */
import { randomBytes } from "node:crypto";
import { mkdtemp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { existsSync } from "node:fs";
import { join, resolve } from "node:path";
import { spawn } from "node:child_process";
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
const port = 19000 + (process.pid % 500); const debugPort = port + 1; const secondDebugPort = port + 2; const base = `http://127.0.0.1:${port}`;
let server; let chrome; let chromeSecond; let cdp; let cdpSecond; let serverLog = "";
const start = async () => { server = spawn(binary, ["--socket", join(directory, "no-codex.sock"), "serve", "--bind", `127.0.0.1:${port}`, "--web-dir", webDir, "--config", config], { stdio: ["ignore", "pipe", "pipe"] }); server.stderr?.on("data", (chunk) => { serverLog += chunk.toString(); }); await waitFor(async () => { try { return (await fetch(`${base}/healthz`)).ok; } catch { return false; } }, "backend health", 15_000).catch((error) => { throw new Error(`${error.message}: ${serverLog}`); }); };
const pairCode = async () => await new Promise((resolve, reject) => { const client = net.createConnection(socket); let data = ""; client.on("connect", () => client.write('{"method":"pairing.get"}\n')); client.on("data", (chunk) => { data += chunk; }); client.on("end", () => { try { resolve(JSON.parse(data).code); } catch (error) { reject(error); } }); client.on("error", reject); });
try {
  await start();
  const code = await waitFor(async () => { try { return await pairCode(); } catch { return false; } }, "pairing code");
  const paired = await fetch(`${base}/api/auth/pair`, { method: "POST", headers: { Origin: base, "Content-Type": "application/json" }, body: JSON.stringify({ code, deviceName: "real-browser-fixture" }) });
  if (!paired.ok) throw new Error(`pairing failed: ${paired.status}`);
  const cookiePair = paired.headers.get("set-cookie")?.split(";")[0]; const cookieParts = cookiePair?.split("="); const cookieName = cookieParts?.shift(); const cookie = cookieParts?.join("="); if (!cookieName || !cookie) throw new Error("pairing cookie missing");
  chrome = spawn(chromium, ["--headless=new", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage", `--remote-debugging-port=${debugPort}`, `--user-data-dir=${join(directory, "profile")}`, "about:blank"], { stdio: "ignore" });
  const target = await waitFor(async () => { try { const list = await (await fetch(`http://127.0.0.1:${debugPort}/json/list`)).json(); return list.find((item) => item.type === "page"); } catch { return false; } }, "Chromium target");
  cdp = new Cdp(target.webSocketDebuggerUrl); await cdp.connect(); await cdp.command("Network.enable"); await cdp.command("Page.enable"); await cdp.command("Runtime.enable"); await cdp.command("Network.setCookie", { name: cookieName, value: cookie, url: `${base}/`, httpOnly: true, sameSite: "Strict" }); await cdp.command("Page.navigate", { url: base });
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
  await evaluate(cdp, `fetch('/api/v2/sessions/${session.id}/turns', {method:'POST', headers:{'Content-Type':'application/json'}, body:JSON.stringify({clientRequestId:'real-browser-turn-a',text:'real browser fixture prompt',attachments:[]})}).then(r=>{if(r.status!==202)throw new Error(r.status);return r.json()})`);
  await waitFor(() => evaluate(cdp, "Boolean(document.querySelector('.approval-card'))"), "permission card");
  await evaluate(cdp, "document.querySelector('.approval-card')?.scrollIntoView({block:'center'}); true");
  await capture("approval-dark"); await evaluate(cdp, "document.documentElement.dataset.theme='light'; true"); await capture("approval-light"); await evaluate(cdp, "document.documentElement.dataset.theme='dark'; true");
  await evaluate(cdp, "(() => { const item=[...document.querySelectorAll('.approval-card button')].find((node)=>node.textContent.includes('Reject')); if(!item)return false; item.click(); return true; })()");
  await waitFor(() => evaluate(cdp, "document.body.innerText.includes('fixture-stream')"), "fixture stream"); await capture("conversation-stream-dark"); await evaluate(cdp, "document.documentElement.dataset.theme='light'; true"); await capture("conversation-light"); await evaluate(cdp, "document.documentElement.dataset.theme='dark'; true");
  await evaluate(cdp, `fetch('/api/v2/sessions/${session.id}/turns', {method:'POST', headers:{'Content-Type':'application/json'}, body:JSON.stringify({clientRequestId:'real-browser-long-running',text:'long-running',attachments:[]})}).then(r=>{if(r.status!==202)throw new Error(r.status);return r.json()})`);
  await cdp.command("Emulation.setDeviceMetricsOverride", { width: 1280, height: 900, deviceScaleFactor: 1, mobile: false });
  await waitFor(() => evaluate(cdp, "Boolean(document.querySelector('button[aria-label=\"Stop active turn\"]'))"), "desktop Stop control");
  await capture("stop-desktop-dark");
  await cdp.command("Emulation.setDeviceMetricsOverride", { width: 390, height: 844, deviceScaleFactor: 1, mobile: true });
  await waitFor(() => evaluate(cdp, "Boolean(document.querySelector('button[aria-label=\"Stop active turn\"]'))"), "mobile Stop control");
  await capture("stop-mobile-dark");
  await evaluate(cdp, "document.querySelector('button[aria-label=\"Stop active turn\"]')?.click(); true");
  await waitFor(() => evaluate(cdp, "!document.querySelector('button[aria-label=\"Stop active turn\"]')"), "terminal cancellation");
  await cdp.command("Emulation.clearDeviceMetricsOverride");
  await evaluate(cdp, "document.querySelector('.back-button')?.click(); true"); await waitFor(() => evaluate(cdp, "document.body.innerText.includes('Deterministic ACP fixture')"), "return Home");
  await evaluate(cdp, "document.documentElement.dataset.theme='light'; true"); await capture("home-light"); await cdp.command("Page.reload", { ignoreCache: true }); await waitFor(() => evaluate(cdp, "document.body.innerText.includes('Deterministic ACP fixture')"), "reload rediscovery");
  const pairing = await evaluate(cdp, "fetch('/api/auth/pairing', {method:'POST', headers:{'Content-Type':'application/json'}, body:'{}'}).then(async response => ({status:response.status, body:await response.json()}))");
  if (pairing.status !== 200 || !pairing.body?.pairingCode) throw new Error(`additional pairing failed: ${JSON.stringify(pairing)}`);
  chromeSecond = spawn(chromium, ["--headless=new", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage", `--remote-debugging-port=${secondDebugPort}`, `--user-data-dir=${join(directory, "profile-second")}`, "about:blank"], { stdio: "ignore" });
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
