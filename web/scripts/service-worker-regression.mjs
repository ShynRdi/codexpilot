#!/usr/bin/env node
import { createServer } from "node:http";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import net from "node:net";

const root = join(fileURLToPath(new URL("..", import.meta.url)), "dist");
const workerPath = join(root, "sw.js");
if (!existsSync(workerPath)) throw new Error("Build web first: web/dist/sw.js is missing");
const worker = readFileSync(workerPath, "utf8");
const cacheName = worker.match(/const CACHE = "([^"]+)"/)?.[1];
if (!cacheName) throw new Error("Could not determine the service-worker cache name");

const testPage = `<!doctype html><meta charset="utf-8"><title>CodexPilot service worker test</title><pre id="result">running</pre><script>
const result = document.querySelector('#result');
const keepAlive = setInterval(() => {}, 1000);
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
async function until(check, label, timeout = 12000) { const start = Date.now(); while (Date.now() - start < timeout) { try { if (await check()) return; } catch {} await sleep(50); } throw new Error('Timed out: ' + label); }
const errors = [];
window.addEventListener('error', (event) => errors.push(String(event.error?.name || event.message || 'window error')));
navigator.serviceWorker?.addEventListener('error', (event) => errors.push(String(event.error?.name || 'service worker error')));
const deadline = (promise, label, timeout = 12000) => Promise.race([promise, new Promise((_, reject) => setTimeout(() => reject(new Error(label + ' timeout')), timeout))]);
(async () => {
  try {
    const oldCache = 'codexpilot-old-cache-fixture';
    await deadline(caches.open(oldCache), 'CacheStorage');
    const registration = await deadline(navigator.serviceWorker.register('/sw.js', { updateViaCache: 'none' }), 'registration');
    const ready = await deadline(navigator.serviceWorker.ready, 'navigator.serviceWorker.ready');
    await until(() => ready.active?.state === 'activated', 'worker activation');
    await until(() => Boolean(navigator.serviceWorker.controller), 'worker controller');
    const shell = await fetch('/manifest.webmanifest', { cache: 'no-store' });
    await until(async () => (await caches.match('/')) instanceof Response, 'cached shell');
    const keys = await caches.keys();
    const apiResponse = await fetch('/api/private', { cache: 'no-store' });
    const cachedApi = await caches.match('/api/private');
    const oldCachePresent = keys.includes(oldCache);
    const currentCachePresent = keys.includes(${JSON.stringify(cacheName)});
    const body = { ok: shell.ok && apiResponse.ok && !oldCachePresent && currentCachePresent && !cachedApi && errors.length === 0, scope: registration.scope, active: ready.active?.state, controller: Boolean(navigator.serviceWorker.controller), shellStatus: shell.status, cacheKeys: keys, apiCached: Boolean(cachedApi), errors };
    result.textContent = JSON.stringify(body, null, 2); clearInterval(keepAlive);
  } catch (error) { result.textContent = JSON.stringify({ ok: false, error: String(error), errors }, null, 2); clearInterval(keepAlive); }
})();
</script>`;

const server = createServer((request, response) => {
  const pathname = new URL(request.url || "/", "http://127.0.0.1").pathname;
  if (pathname === "/sw.js") { response.writeHead(200, { "content-type": "application/javascript; charset=utf-8", "cache-control": "no-store", "content-length": Buffer.byteLength(worker), "connection": "close" }); response.end(worker); return; }
  if (pathname === "/service-worker-test.html" || pathname === "/") { response.writeHead(200, { "content-type": "text/html" }); response.end(testPage); return; }
  if (pathname === "/manifest.webmanifest") { response.writeHead(200, { "content-type": "application/manifest+json" }); response.end('{"name":"CodexPilot","start_url":"/"}'); return; }
  if (pathname === "/api/private") { response.writeHead(200, { "content-type": "application/json", "cache-control": "no-store" }); response.end('{"private":true}'); return; }
  if (pathname.endsWith(".svg")) { response.writeHead(200, { "content-type": "image/svg+xml" }); response.end("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1 1'><rect width='1' height='1'/></svg>"); return; }
  response.writeHead(404); response.end("not found");
});

function websocketFrame(payload) {
  const body = Buffer.from(payload);
  const mask = randomBytes(4);
  let header;
  if (body.length < 126) header = Buffer.from([0x81, 0x80 | body.length]);
  else if (body.length < 65536) { header = Buffer.alloc(4); header[0] = 0x81; header[1] = 0xFE; header.writeUInt16BE(body.length, 2); }
  else { header = Buffer.alloc(10); header[0] = 0x81; header[1] = 0xFF; header.writeBigUInt64BE(BigInt(body.length), 2); }
  const masked = Buffer.from(body); for (let index = 0; index < masked.length; index += 1) masked[index] ^= mask[index % 4];
  return Buffer.concat([header, mask, masked]);
}

async function connectDevTools(wsUrl) {
  const parsed = new URL(wsUrl); const socket = net.createConnection(Number(parsed.port), parsed.hostname);
  const messages = []; const pending = new Map(); let buffer = Buffer.alloc(0); let nextId = 1;
  const handshake = new Promise((resolve, reject) => {
    const key = randomBytes(16).toString("base64");
    const onData = (chunk) => {
      buffer = Buffer.concat([buffer, chunk]); const marker = buffer.indexOf("\r\n\r\n");
      if (marker < 0) return;
      const status = buffer.subarray(0, marker).toString(); buffer = buffer.subarray(marker + 4);
      socket.off("data", onData); if (!status.includes(" 101 ")) reject(new Error(`DevTools WebSocket handshake failed: ${status.split("\r\n")[0]}`)); else resolve();
    };
    socket.on("data", onData); socket.once("error", reject); socket.once("connect", () => socket.write(`GET ${parsed.pathname}${parsed.search} HTTP/1.1\r\nHost: ${parsed.host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: ${key}\r\nSec-WebSocket-Version: 13\r\n\r\n`));
  });
  await handshake;
  const onFrame = (chunk) => {
    buffer = Buffer.concat([buffer, chunk]);
    while (buffer.length >= 2) {
      const first = buffer[0]; const second = buffer[1]; let length = second & 0x7f; let offset = 2;
      if (length === 126) { if (buffer.length < 4) return; length = buffer.readUInt16BE(2); offset = 4; }
      else if (length === 127) { if (buffer.length < 10) return; length = Number(buffer.readBigUInt64BE(2)); offset = 10; }
      const masked = Boolean(second & 0x80); if (masked) offset += 4;
      if (buffer.length < offset + length) return;
      let payload = buffer.subarray(offset, offset + length); buffer = buffer.subarray(offset + length);
      if (masked) { const mask = buffer.subarray(offset - 4 - length, offset - length); payload = Buffer.from(payload); for (let index = 0; index < payload.length; index += 1) payload[index] ^= mask[index % 4]; }
      const opcode = first & 0x0f;
      if (opcode === 0x1) { const message = JSON.parse(payload.toString()); if (message.id && pending.has(message.id)) { const entry = pending.get(message.id); pending.delete(message.id); if (message.error) entry.reject(new Error(message.error.message)); else entry.resolve(message.result); } else messages.push(message); }
      if (opcode === 0x9) socket.write(websocketFrame(payload.toString()));
    }
  };
  socket.on("data", onFrame);
  const send = (method, params = {}) => new Promise((resolve, reject) => { const id = nextId++; pending.set(id, { resolve, reject }); socket.write(websocketFrame(JSON.stringify({ id, method, params }))); });
  return { send, close: () => socket.destroy(), messages };
}

async function chromium(url) {
  const child = spawn("/usr/bin/chromium", ["--headless=new", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage", "--hide-scrollbars", "--remote-debugging-port=0", `--user-data-dir=/tmp/codexpilot-sw-${process.pid}`, "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
  let stderr = ""; let devtools;
  try {
    devtools = await new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error(`Chromium DevTools startup timed out: ${stderr}`)), 10_000);
      child.stderr.on("data", (chunk) => { stderr += chunk.toString(); const match = stderr.match(/DevTools listening on (ws:\/\/[^\s]+)/); if (match) { clearTimeout(timer); resolve(match[1]); } });
      child.once("error", reject); child.once("exit", (code) => reject(new Error(`Chromium exited ${code}: ${stderr}`)));
    });
    const browserUrl = new URL(devtools); const list = await (await fetch(`http://${browserUrl.hostname}:${browserUrl.port}/json/list`)).json();
    const page = list.find((entry) => entry.type === "page"); if (!page?.webSocketDebuggerUrl) throw new Error("Chromium page target unavailable");
    const cdp = await connectDevTools(page.webSocketDebuggerUrl); await cdp.send("Runtime.enable"); await cdp.send("Page.enable"); await cdp.send("Page.navigate", { url });
    const deadlineAt = Date.now() + 22_000; let value = "running";
    while (Date.now() < deadlineAt) {
      const evaluation = await cdp.send("Runtime.evaluate", { expression: "document.querySelector('#result')?.textContent || ''", returnByValue: true });
      value = evaluation.result?.value || "running"; if (value !== "running") { cdp.close(); child.kill("SIGTERM"); return value; }
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
    cdp.close(); throw new Error(`Chromium page timed out: ${value}`);
  } finally { if (!child.killed) child.kill("SIGTERM"); }
}

server.listen(0, "127.0.0.1", async () => {
  try {
    const { port } = server.address();
    const output = await chromium(`http://localhost:${port}/service-worker-test.html`);
    const result = JSON.parse(output);
    if (!result.ok) throw new Error(`Service-worker regression failed: ${JSON.stringify(result)}`);
    console.log(JSON.stringify({ browser: "Chromium", realServiceWorker: result }, null, 2)); server.close();
  } catch (error) { server.close(() => { throw error; }); }
});
