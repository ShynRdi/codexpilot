#!/usr/bin/env node
import { createServer } from "node:http";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, extname } from "node:path";
import { fileURLToPath } from "node:url";
import { spawn } from "node:child_process";

const root = join(fileURLToPath(new URL("..", import.meta.url)), "dist");
if (!existsSync(root)) throw new Error("Build web first: web/dist is missing");
const js = readdirSync(join(root, "assets")).find((name) => name.endsWith(".js"));
const css = readdirSync(join(root, "assets")).find((name) => name.endsWith(".css"));
if (!js || !css) throw new Error("Production assets are missing");

const scenarios = ["success", "permission-denied", "permission-timeout", "service-worker-failure", "service-worker-timeout", "existing-subscription", "subscription-rejection", "subscription-timeout", "late-subscription", "backend-timeout", "duplicate-click"];
const publicKeyBytes = Uint8Array.from({ length: 65 }, (_, index) => index + 1);
const publicKey = Buffer.from(publicKeyBytes).toString("base64").replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");

function fixtureHtml(scenario) {
  return `<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover"><link rel="stylesheet" href="/assets/${css}"><pre id="result">running</pre><div id="root"></div><script>
const scenario = ${JSON.stringify(scenario)};
const result = document.querySelector('#result');
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
async function until(check, label, timeout = 12000) { const start = Date.now(); while (Date.now() - start < timeout) { try { if (check()) return; } catch {} await sleep(50); } throw new Error('Timed out: ' + label); }
const bytes = Uint8Array.from({ length: 65 }, (_, index) => index + 1);
const subscription = { endpoint: 'https://updates.push.services.mozilla.com/wpush/v2/fixture', expirationTime: null, options: { applicationServerKey: bytes.buffer }, toJSON: () => ({ endpoint: 'https://updates.push.services.mozilla.com/wpush/v2/fixture', expirationTime: null, keys: { p256dh: 'AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA', auth: 'AQIDBAUGBwgJCQ' } }) };
let currentSubscription = scenario === 'existing-subscription' ? subscription : null;
let permission = 'default';
const fakePushManager = {
  getSubscription: () => Promise.resolve(currentSubscription),
  subscribe: () => {
    if (scenario === 'subscription-rejection') return Promise.reject(new DOMException('Push service rejected the request', 'NotAllowedError'));
    if (scenario === 'subscription-timeout') return new Promise(() => {});
    if (scenario === 'late-subscription') return new Promise((resolve) => setTimeout(() => { currentSubscription = subscription; resolve(subscription); }, 21000));
    currentSubscription = subscription; return Promise.resolve(subscription);
  }
};
const fakeRegistration = { scope: location.origin + '/', active: scenario === 'service-worker-timeout' ? null : { state: 'activated' }, pushManager: fakePushManager, addEventListener: () => {} };
const fakeServiceWorker = {
  controller: {},
  addEventListener: () => {},
  register: () => scenario === 'service-worker-failure' ? Promise.reject(new DOMException('Registration failed', 'SecurityError')) : Promise.resolve(fakeRegistration),
  ready: scenario === 'service-worker-timeout' ? new Promise(() => {}) : Promise.resolve(fakeRegistration)
};
Object.defineProperty(navigator, 'serviceWorker', { configurable: true, value: fakeServiceWorker });
Object.defineProperty(window, 'PushManager', { configurable: true, value: function PushManager() {} });
Object.defineProperty(window, 'Notification', { configurable: true, value: { get permission() { return permission; }, requestPermission: () => {
  if (scenario === 'permission-timeout') return new Promise(() => {});
  permission = scenario === 'permission-denied' ? 'denied' : 'granted'; return Promise.resolve(permission);
} } });
window.addEventListener('load', async () => {
  try {
    await until(() => document.querySelector('.app-shell'), 'app shell');
    document.querySelector('.mobile-tabs .nav-button:last-child')?.click();
    await until(() => [...document.querySelectorAll('.more-card')].some((item) => item.textContent?.includes('Notifications')), 'More screen');
    [...document.querySelectorAll('.more-card')].find((item) => item.textContent?.includes('Notifications'))?.click();
    await until(() => document.querySelector('.notifications-screen'), 'Notifications screen');
    await until(() => [...document.querySelectorAll('button')].some((item) => item.textContent?.includes('Enable')), 'Enable button');
    const enable = [...document.querySelectorAll('button')].find((item) => item.textContent?.includes('Enable'));
    enable?.click();
    if (scenario === 'duplicate-click') enable?.click();
    const long = scenario === 'permission-timeout' || scenario === 'service-worker-timeout' || scenario === 'subscription-timeout' || scenario === 'late-subscription' || scenario === 'backend-timeout';
    await until(() => ['Enabled', 'Failed', 'Timed out'].includes(document.querySelector('.push-diagnostics summary strong')?.textContent || ''), scenario === 'late-subscription' ? 'late subscription recovery' : 'operation recovery', long ? 26000 : 9000);
    await sleep(120);
    const operation = document.querySelector('.push-diagnostics summary strong')?.textContent || '';
    const error = document.querySelector('.error-banner')?.textContent || '';
    const postState = await (await fetch('/api/test-state')).json();
    const postCount = Number(postState.postCount || 0);
    const expectedSuccess = scenario === 'success' || scenario === 'existing-subscription' || scenario === 'duplicate-click';
    const expectedTimeout = ['permission-timeout', 'service-worker-timeout', 'subscription-timeout', 'late-subscription', 'backend-timeout'].includes(scenario);
    const notBusy = !document.querySelector('[aria-busy="true"]');
    const backendMayRejectAfterDeadline = scenario === 'backend-timeout';
    const ok = expectedSuccess ? operation === 'Enabled' && notBusy : backendMayRejectAfterDeadline ? ['Timed out', 'Failed'].includes(operation) && notBusy : expectedTimeout ? operation === 'Timed out' && notBusy : operation === 'Failed' && notBusy;
    if (scenario === 'duplicate-click' && postCount !== 1) throw new Error('Duplicate clicks caused ' + postCount + ' backend registrations');
    if (!ok) throw new Error('Unexpected result: operation=' + operation + ', error=' + error + ', body=' + document.body.innerText.slice(-1200));
    result.textContent = JSON.stringify({ ok: true, scenario, operation, postCount, error: error.trim() }, null, 2);
  } catch (error) { result.textContent = JSON.stringify({ ok: false, scenario, error: String(error) }, null, 2); }
});
</script><script type="module" src="/assets/${js}"></script>`;
}

let postCount = 0;
let pushSubscribed = false;
let activeScenario = "success";
const server = createServer((request, response) => {
  const url = new URL(request.url || "/", "http://127.0.0.1");
  const scenario = url.pathname === "/push-fixture.html" ? (url.searchParams.get("scenario") || "success") : activeScenario;
  if (url.pathname === "/push-fixture.html") { activeScenario = scenario; response.writeHead(200, { "content-type": "text/html" }); response.end(fixtureHtml(scenario)); return; }
  if (url.pathname.startsWith("/assets/")) {
    const file = join(root, url.pathname.slice(1));
    if (!file.startsWith(root) || !existsSync(file)) { response.writeHead(404); response.end(); return; }
    const contentType = { ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml" }[extname(file)] || "application/octet-stream";
    response.writeHead(200, { "content-type": contentType }); response.end(readFileSync(file)); return;
  }
  if (url.pathname === "/api/auth/state") return json(response, { paired: true });
  if (url.pathname === "/api/sessions") return json(response, { workspaces: {} });
  if (url.pathname === "/api/capabilities") return json(response, { commands: [] });
  if (url.pathname === "/api/auth/push/status") return json(response, { supported: true, secureOrigin: true, vapid: { configured: true, subjectConfigured: true, publicKey }, subscription: { subscribed: pushSubscribed }, preferences: { enabled: true, completed: true, failed: true, approval: true, goal: true, usage: true } });
  if (url.pathname === "/api/auth/push" && request.method === "POST") { postCount += 1; if (scenario === "backend-timeout") { setTimeout(() => json(response, { error: "fixture timeout" }, 504), 15_000); return; } pushSubscribed = true; return json(response, { ok: true }); }
  if (url.pathname === "/api/test-state") return json(response, { postCount });
  if (url.pathname.startsWith("/api/")) return json(response, {});
  response.writeHead(404); response.end("not found");
});

function json(response, body, status = 200) { response.writeHead(status, { "content-type": "application/json", "cache-control": "no-store" }); response.end(JSON.stringify(body)); }

function chromium(url) {
  return new Promise((resolve, reject) => {
    const chromium = process.env.CODEXPILOT_CHROMIUM || ["/usr/bin/chromium", "/usr/bin/chromium-browser", "/usr/bin/google-chrome", "/usr/bin/google-chrome-stable"].find((candidate) => existsSync(candidate)) || "chromium";
    const child = spawn(chromium, ["--headless=new", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage", "--disable-background-networking", "--hide-scrollbars", "--window-size=390,844", "--virtual-time-budget=30000", "--dump-dom", url], { stdio: ["ignore", "pipe", "pipe"] });
    let output = ""; let error = "";
    const timer = setTimeout(() => { child.kill("SIGTERM"); reject(new Error(`Chromium timed out: ${error}`)); }, 36000);
    child.stdout.on("data", (chunk) => { output += chunk; }); child.stderr.on("data", (chunk) => { error += chunk; });
    child.on("error", reject); child.on("close", (code) => { clearTimeout(timer); if (code && !output) reject(new Error(`Chromium exited ${code}: ${error}`)); else resolve(output); });
  });
}

server.listen(0, "127.0.0.1", async () => {
  const { port } = server.address(); const results = [];
  try {
    for (const scenario of scenarios) {
      postCount = 0; pushSubscribed = false;
      const output = await chromium(`http://127.0.0.1:${port}/push-fixture.html?scenario=${scenario}`);
      const match = output.match(/<pre id="result">([\s\S]*?)<\/pre>/); if (!match) throw new Error(`No result for ${scenario}`);
      const result = JSON.parse(match[1].replaceAll("&quot;", '"').replaceAll("&amp;", "&")); results.push(result);
      if (!result.ok) throw new Error(`Push regression failed: ${JSON.stringify(result)}`);
    }
    console.log(JSON.stringify({ browser: "Chromium", scenarios: results }, null, 2)); server.close();
  } catch (error) { server.close(() => { throw error; }); }
});
