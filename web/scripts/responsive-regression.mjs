#!/usr/bin/env node
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { existsSync } from "node:fs";
import { join, extname } from "node:path";
import { fileURLToPath } from "node:url";
import { spawn } from "node:child_process";

const root = join(fileURLToPath(new URL("..", import.meta.url)), "dist");
const threadId = "fixture-thread-ios-layout";
const models = {
  data: [
    { id: "catalog-gpt-5-2", model: "gpt-5.2", displayName: "GPT-5.2", description: "A balanced native model with a long but safe description.", defaultReasoningEffort: "medium", isDefault: true, hidden: false, supportedReasoningEfforts: [
      { reasoningEffort: "low", description: "Fast responses for small changes." },
      { reasoningEffort: "medium", description: "The native default for everyday work." },
      { reasoningEffort: "high", description: "More deliberate reasoning for complex work." },
    ] },
    { id: "catalog-gpt-5-mini", model: "gpt-5-mini", displayName: "GPT-5 mini", description: "A second catalog option with a structured effort list.", defaultReasoningEffort: "low", isDefault: false, hidden: false, supportedReasoningEfforts: [
      { reasoningEffort: "low", description: "Fast and focused." },
      { reasoningEffort: "high", description: "More careful analysis." },
    ] },
  ],
};
const longName = "A session title with a deliberately long unbroken_identifier_that_must_not_expand_the_mobile_layout";
const workspaces = {
  "/tmp/codexpilot-ui-fixture-with-a-very-long-workspace-name-and-path/": [
    { loadedOnDaemon: true, thread: { id: threadId, name: longName, title: longName, model: "gpt-5.2", status: { type: "idle" }, updatedAt: "2026-12-04T00:00:00Z", preview: "A long preview with a filesystem/path/and-unbroken-token-that-should-wrap-safely." } },
  ],
};
const history = [{ turn: { items: [
  { type: "userMessage", text: "Please inspect this very long request with an unbroken token: " + "x".repeat(280) },
  { type: "agentMessage", text: "# Fixture response\n\n| Column | Value |\n| --- | --- |\n| Workspace | `/tmp/a-very-long-path` |\n\n```rust\n" + "let long_identifier_".repeat(30) + ";\n```" },
] } }];
const telemetry = {
  collectedAt: 1796342400,
  native: { usage: { summary: { lifetimeTokens: 12400 } }, rateLimits: { accountId: "fixture-account", rateLimitsByLimitId: { primary: { limitId: "primary", limitName: "Primary", planType: "plus", primary: { usedPercent: 42, windowDurationMins: 300, resetsAt: 1796346000 }, secondary: { usedPercent: 18, windowDurationMins: 10080, resetsAt: 1796947200 } } } } },
  analytics: { coverage: { partial: false }, totals: { totalTokens: 1240, inputTokens: 900, outputTokens: 340, turns: 3 }, daily: [{ date: "2026-12-03", tokens: 820, turns: 2 }, { date: "2026-12-04", tokens: 420, turns: 1 }], byModel: [{ model: "gpt-5.2", tokens: 1240, turns: 3 }], byWorkspace: [{ workspace: "codexpilot-ui-fixture", tokens: 1240, turns: 3 }] },
  host: { application: "running", codexProtocolVersion: "0.173.0", codexDaemonConnected: true, activeSessions: 1, uptimeSeconds: 7200, memory: { availableBytes: 1073741824 }, telemetryStorageBytes: 65536 },
};
const productivityPrompts = [{ id: "fixture-prompt", title: "Feature implementation", body: "Implement {{feature}} in {{workspace}}.", category: "Feature", tags: ["build"], builtin: true }];
const productivityWorkflows = [{ id: "fixture-workflow", name: "Feature development", description: "A careful manual workflow.", builtin: true, steps: [{ id: "step-1", title: "Inspect", instructions: "Inspect the selected workspace.", checkpoint: true }, { id: "step-2", title: "Verify", instructions: "Run the focused checks.", checkpoint: true }] }];

const fixtureHtml = `<!doctype html><meta charset="utf-8"><title>CodexPilot responsive regression</title><style>html,body{margin:0;overflow:hidden;background:#101013;color:#f5f3fa;font:14px system-ui}#result{white-space:pre-wrap;padding:16px}#app{display:block;width:100vw;height:100vh;border:0}</style><pre id="result">running</pre><iframe id="app" src="/" title="CodexPilot fixture"></iframe><script>
const result = document.querySelector('#result');
const frame = document.querySelector('#app');
const requestedWidth = Number(new URL(location.href).searchParams.get('width')) || 390;
const requestedHeight = Number(new URL(location.href).searchParams.get('height')) || 844;
frame.style.width = requestedWidth + 'px';
frame.style.height = requestedHeight + 'px';
if (new URL(location.href).searchParams.has('screenshot')) { result.style.display = 'none'; document.body.style.width = requestedWidth + 'px'; }
const failures = [];
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
async function until(check, label, timeout = 9000) { const start = Date.now(); while (Date.now() - start < timeout) { try { if (check()) return; } catch {} await sleep(50); } throw new Error('Timed out: ' + label); }
function doc() { return frame.contentDocument; }
function visible(element) { const style = frame.contentWindow.getComputedStyle(element); return style.display !== 'none' && style.visibility !== 'hidden'; }
function reportOverflow(label) {
  const root = doc().documentElement;
  if (root.scrollWidth > root.clientWidth + 1) failures.push(label + ': page scrollWidth=' + root.scrollWidth + ' clientWidth=' + root.clientWidth);
  const allowed = (element) => { const style = frame.contentWindow.getComputedStyle(element); return ['auto','scroll'].includes(style.overflowX) || (style.overflowX === 'hidden' && style.textOverflow === 'ellipsis') || element.matches('.code-block,.message-scroll,.model-list,.quick-find-results,.message-avatar'); };
  const offenders = [...doc().querySelectorAll('*')].filter((element) => visible(element) && element.scrollWidth > element.clientWidth + 1 && !allowed(element)).sort((a, b) => b.scrollWidth - a.scrollWidth).slice(0, 15);
  if (offenders.length) failures.push(label + ': overflowing descendants=' + offenders.map((element) => (element.className || element.tagName) + '(' + element.scrollWidth + '/' + element.clientWidth + ')').join(','));
  [...doc().querySelectorAll('button,input,textarea')].filter(visible).forEach((element) => { const box = element.getBoundingClientRect(); if (box.left < -1 || box.right > root.clientWidth + 1) { const style = frame.contentWindow.getComputedStyle(element); const parentStyle = frame.contentWindow.getComputedStyle(element.parentElement); failures.push(label + ': control outside viewport=' + (element.getAttribute('aria-label') || element.textContent?.trim().slice(0, 30) || element.tagName) + '(' + box.left + '/' + box.right + '/' + root.clientWidth + ', parent=' + element.parentElement?.className + ', css=' + style.width + ', parentCss=' + parentStyle.width + ', grid=' + parentStyle.gridTemplateColumns + ')'); } });
}
function reportMobileEditors(label) {
  if (requestedWidth > 760) return;
  [...doc().querySelectorAll('input:not([type="hidden"]),textarea,select,[contenteditable="true"]')].filter(visible).forEach((element) => {
    const size = Number.parseFloat(frame.contentWindow.getComputedStyle(element).fontSize);
    if (size < 16) failures.push(label + ': editable control is ' + size + 'px (' + (element.getAttribute('aria-label') || element.getAttribute('placeholder') || element.tagName) + ')');
  });
}
function reportConversationChrome(label) {
  const primaryHeaders = doc().querySelectorAll('.conversation-header');
  if (primaryHeaders.length !== 1 || doc().querySelectorAll('.topbar').length !== 0) failures.push(label + ': expected exactly one compact conversation header');
  const search = doc().querySelector('.conversation-header .quick-find-trigger');
  if (!search || !visible(search)) failures.push(label + ': conversation search control is not visible');
}
function reportLatestPosition(label) {
  const latest = doc().querySelector('.jump-button');
  const composer = doc().querySelector('.composer');
  if (!composer) { failures.push(label + ': composer is missing'); return; }
  if (!latest) return;
  const latestBox = latest.getBoundingClientRect();
  const composerBox = composer.getBoundingClientRect();
  if (latestBox.bottom > composerBox.top + 1 && latestBox.top < composerBox.bottom - 1) failures.push(label + ': Latest intersects composer');
  if (composerBox.left < -1 || composerBox.right > doc().documentElement.clientWidth + 1 || composerBox.bottom > doc().documentElement.clientHeight + 1) failures.push(label + ': composer is outside the available viewport');
  const send = doc().querySelector('.send-button');
  if (send) { const sendBox = send.getBoundingClientRect(); if (sendBox.bottom > doc().documentElement.clientHeight + 1) failures.push(label + ': send button is outside the available viewport'); }
}
function clickText(selector, text) { const element = [...doc().querySelectorAll(selector)].find((item) => item.textContent?.includes(text)); if (!element) throw new Error('Missing ' + text); element.click(); }
async function screen(label, selector, text) { clickText(selector, text); await sleep(120); reportOverflow(label); }
async function openMoreCard(label, title) {
  clickText('.mobile-tabs .nav-button', 'More');
  await until(() => Boolean(doc().querySelector('[data-testid="more-root"]')), label + ' More screen');
  clickText('.more-card', title);
  await until(() => Boolean(doc().querySelector('.screen')), label + ' screen');
}
async function run() {
  await until(() => Boolean(doc().querySelector('.app-shell')), 'authenticated app shell');
  await sleep(250);
  if (new URL(location.href).searchParams.has('usage-screenshot')) {
    await openMoreCard('Usage screenshot', 'Usage');
    await until(() => Boolean(doc().querySelector('.usage-screen')), 'Usage screen');
    await sleep(800);
    result.style.display = 'none';
    return;
  }
  if (new URL(location.href).searchParams.has('prompt-screenshot')) {
    clickText('.mobile-tabs .nav-button', 'More'); await sleep(160); clickText('.more-card', 'Prompt library'); await sleep(700); result.style.display = 'none'; return;
  }
  if (new URL(location.href).searchParams.has('workflow-screenshot')) {
    clickText('.mobile-tabs .nav-button', 'More'); await sleep(160); clickText('.more-card', 'Workflows'); await sleep(700); result.style.display = 'none'; return;
  }
  for (const [query, title] of [['device-screenshot', 'Devices'], ['host-screenshot', 'Hosts'], ['notification-screenshot', 'Notifications'], ['connectivity-screenshot', 'Connectivity'], ['security-screenshot', 'Security activity']]) {
    if (new URL(location.href).searchParams.has(query)) {
      clickText('.mobile-tabs .nav-button', 'More'); await sleep(160); clickText('.more-card', title); await sleep(700); result.style.display = 'none'; return;
    }
  }
  reportOverflow('home');
  reportMobileEditors('home');
  await screen('agents', '.mobile-tabs .nav-button', 'Agents');
  await until(() => doc().querySelector('.topbar-title')?.textContent?.includes('Agents'), 'Agents screen');
  reportMobileEditors('agents');
  await screen('workspaces', '.mobile-tabs .nav-button', 'Projects');
  reportMobileEditors('workspaces');
  await screen('activity', '.mobile-tabs .nav-button', 'Activity');
  await openMoreCard('Usage', 'Usage');
  await until(() => Boolean(doc().querySelector('.usage-screen')), 'Usage screen');
  reportOverflow('usage');
  reportMobileEditors('usage');
  await screen('more', '.mobile-tabs .nav-button', 'More');
  reportOverflow('more');
  for (const [label, title] of [['devices', 'Devices'], ['hosts', 'Hosts'], ['notifications', 'Notifications'], ['connectivity', 'Connectivity'], ['security', 'Security activity']]) {
    clickText('.more-card', title);
    await sleep(140);
    reportOverflow(label);
    reportMobileEditors(label);
    const back = doc().querySelector('.back-link');
    if (!back) throw new Error('Missing More back link for ' + label);
    back.click();
    await sleep(120);
  }
  clickText('.more-card', 'Settings');
  await sleep(120);
  reportOverflow('settings-final');
  await screen('home-again', '.mobile-tabs .nav-button', 'Home');
  const session = doc().querySelector('.recent-list .session-row-card'); if (!session) throw new Error('Missing fixture session'); session.click();
  await until(() => Boolean(doc().querySelector('.conversation-screen')), 'conversation'); await sleep(250); reportOverflow('conversation'); reportMobileEditors('conversation'); reportConversationChrome('conversation');
  const conversationSearch = doc().querySelector('.conversation-header .quick-find-trigger'); conversationSearch?.click(); await until(() => Boolean(doc().querySelector('.quick-find')), 'conversation search'); reportMobileEditors('quick-find'); doc().querySelector('.quick-find-foot button')?.click();
  const messageScroll = doc().querySelector('.message-scroll'); if (messageScroll) { messageScroll.scrollTop = 0; messageScroll.dispatchEvent(new Event('scroll', { bubbles: true })); await sleep(80); reportLatestPosition('latest'); }
  const originalFetch = frame.contentWindow.fetch.bind(frame.contentWindow); const requests = [];
  frame.contentWindow.fetch = (input, init) => { if (init?.method === 'POST') requests.push({ input: String(input), body: init.body ? JSON.parse(String(init.body)) : null }); return originalFetch(input, init); };
  const more = doc().querySelector('.conversation-actions .icon-button'); if (!more) throw new Error('Missing conversation actions'); more.click();
  await until(() => Boolean(doc().querySelector('.command-popover')), 'command palette'); reportMobileEditors('command-palette'); clickText('.command-item', '/model');
  await until(() => Boolean(doc().querySelector('.model-panel')), 'model panel');
  if (doc().body.innerText.includes('[object Object]')) throw new Error('Structured reasoning option rendered as [object Object]');
  if (!doc().querySelector('.reasoning-option')) throw new Error('Missing normalized reasoning options');
  reportMobileEditors('model-panel');
  if (new URL(location.href).searchParams.has('model-screenshot')) { result.style.display = 'none'; return; }
  clickText('.reasoning-option', 'High'); await sleep(80);
  clickText('.model-panel-actions button', 'Apply'); await sleep(250);
  const settingsRequest = requests.find((request) => request.input.includes('/settings'));
  if (!settingsRequest || settingsRequest.body?.model !== 'gpt-5.2' || settingsRequest.body?.effort !== 'high') throw new Error('Native settings payload did not contain the selected model and effort: ' + JSON.stringify(requests));
  reportOverflow('model-panel');
  result.textContent = JSON.stringify({ ok: failures.length === 0, failures, modelRequest: settingsRequest.body }, null, 2);
}
run().catch((error) => { result.textContent = JSON.stringify({ ok: false, error: String(error), failures }, null, 2); });
</script>`;

function json(response, body, status = 200) {
  response.writeHead(status, { "content-type": "application/json", "cache-control": "no-store" });
  response.end(JSON.stringify(body));
}

const server = createServer(async (request, response) => {
  const url = new URL(request.url || "/", "http://127.0.0.1");
  if (url.pathname === "/responsive-fixture.html") { response.writeHead(200, { "content-type": "text/html" }); response.end(fixtureHtml); return; }
  if (url.pathname === "/api/auth/state") return json(response, { paired: true });
  if (url.pathname === "/api/auth/devices") return json(response, { devices: [{ id: "fixture-device", name: "Fixture iPhone", createdAt: 1796342400, lastSeen: 1796342400, current: true }], limit: 8 });
  if (url.pathname === "/api/host") return json(response, { hostId: "fixture-host", hostName: "Fixture workstation", codexProtocolVersion: "0.173.0", secureOrigin: true });
  if (url.pathname === "/api/auth/security-events") return json(response, { events: [{ event: "device_paired", at: 1796342400, deviceId: "fixture-device" }] });
  if (url.pathname === "/api/auth/push/status") return json(response, { supported: true, secureOrigin: true, vapid: { configured: true, subjectConfigured: true, publicKey: "fixture-public-key" }, subscription: { subscribed: false }, preferences: { enabled: true, completed: true, failed: true, approval: true, goal: true, usage: true } });
  if (url.pathname === "/api/auth/push/preferences") return json(response, { preferences: { enabled: true, completed: true, failed: true, approval: true, goal: true, usage: true } });
  if (url.pathname === "/api/sessions") return json(response, { workspaces });
  if (url.pathname === "/api/capabilities") return json(response, { commands: [] });
  if (url.pathname === "/api/models") return json(response, models);
  if (url.pathname === "/api/telemetry") return json(response, telemetry);
  if (url.pathname === "/api/productivity/prompts") return json(response, productivityPrompts);
  if (url.pathname === "/api/productivity/workflows") return json(response, productivityWorkflows);
  if (url.pathname === "/api/productivity/executions") return json(response, []);
  if (url.pathname === "/api/productivity/preferences") return json(response, { pinnedSessions: [], favoriteWorkspaces: [] });
  if (url.pathname === "/api/productivity/agents") return json(response, { supported: false, agents: [], reason: "Fixture: native hierarchy unavailable" });
  if (url.pathname === "/api/productivity/search") return json(response, []);
  if (url.pathname.endsWith("/history")) return json(response, history);
  if (url.pathname === "/api/approvals") return json(response, { approvals: [] });
  if (url.pathname.endsWith("/approvals")) return json(response, { approvals: [] });
  if (url.pathname.endsWith("/goal")) return json(response, { goal: null });
  if (request.method === "POST") return json(response, { ok: true, thread: { id: threadId } });
  if (url.pathname.startsWith("/api/")) return json(response, {});
  const relative = url.pathname === "/" ? "/index.html" : url.pathname;
  const file = join(root, relative);
  if (!file.startsWith(root) || !existsSync(file)) { response.writeHead(404); response.end("not found"); return; }
  const contentType = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".webmanifest": "application/manifest+json" }[extname(file)] || "application/octet-stream";
  response.writeHead(200, { "content-type": contentType }); response.end(await readFile(file));
});

function chromiumDom(args) {
  return new Promise((resolve, reject) => {
    const child = spawn("/usr/bin/chromium", args, { stdio: ["ignore", "pipe", "pipe"] });
    let output = "";
    let error = "";
    const timer = setTimeout(() => { child.kill("SIGTERM"); output ? resolve(output) : reject(new Error(`Chromium timed out: ${error}`)); }, 22000);
    child.stdout.on("data", (chunk) => { output += chunk; });
    child.stderr.on("data", (chunk) => { error += chunk; });
    child.on("error", (cause) => { clearTimeout(timer); reject(cause); });
    child.on("close", (code) => { clearTimeout(timer); if (output) resolve(output); else reject(new Error(`Chromium exited ${code}: ${error}`)); });
  });
}

server.listen(0, "127.0.0.1", () => {
  const { port } = server.address();
  const results = [];
  (async () => {
    try {
      if (process.argv.includes("--screenshots")) {
        for (const viewport of [{ width: 390, height: 844, name: "iphone-390" }, { width: 1280, height: 900, name: "desktop" }]) {
          await chromiumDom(["--headless=new", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage", "--disable-background-networking", "--hide-scrollbars", "--window-size=1400,1100", `--screenshot=/tmp/codexpilot-${viewport.name}.png`, "--virtual-time-budget=12000", "--dump-dom", `http://127.0.0.1:${port}/responsive-fixture.html?width=${viewport.width}&height=${viewport.height}&screenshot=1`]);
        }
        await chromiumDom(["--headless=new", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage", "--disable-background-networking", "--hide-scrollbars", "--window-size=1400,1100", "--screenshot=/tmp/codexpilot-model-picker.png", "--virtual-time-budget=12000", "--dump-dom", `http://127.0.0.1:${port}/responsive-fixture.html?width=390&height=844&screenshot=1&model-screenshot=1`]);
        await chromiumDom(["--headless=new", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage", "--disable-background-networking", "--hide-scrollbars", "--window-size=1400,1100", "--screenshot=/tmp/codexpilot-usage.png", "--virtual-time-budget=12000", "--dump-dom", `http://127.0.0.1:${port}/responsive-fixture.html?width=390&height=844&screenshot=1&usage-screenshot=1`]);
        await chromiumDom(["--headless=new", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage", "--disable-background-networking", "--hide-scrollbars", "--window-size=1400,1100", "--screenshot=/tmp/codexpilot-prompts.png", "--virtual-time-budget=12000", "--dump-dom", `http://127.0.0.1:${port}/responsive-fixture.html?width=390&height=844&screenshot=1&prompt-screenshot=1`]);
        await chromiumDom(["--headless=new", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage", "--disable-background-networking", "--hide-scrollbars", "--window-size=1400,1100", "--screenshot=/tmp/codexpilot-workflows.png", "--virtual-time-budget=12000", "--dump-dom", `http://127.0.0.1:${port}/responsive-fixture.html?width=390&height=844&screenshot=1&workflow-screenshot=1`]);
        for (const [name, query] of [["devices", "device-screenshot"], ["hosts", "host-screenshot"], ["notifications", "notification-screenshot"], ["connectivity", "connectivity-screenshot"], ["security", "security-screenshot"]]) {
          await chromiumDom(["--headless=new", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage", "--disable-background-networking", "--hide-scrollbars", "--window-size=1400,1100", `--screenshot=/tmp/codexpilot-${name}.png`, "--virtual-time-budget=12000", "--dump-dom", `http://127.0.0.1:${port}/responsive-fixture.html?width=390&height=844&screenshot=1&${query}=1`]);
        }
        console.log(JSON.stringify({ screenshots: ["/tmp/codexpilot-iphone-390.png", "/tmp/codexpilot-model-picker.png", "/tmp/codexpilot-usage.png", "/tmp/codexpilot-prompts.png", "/tmp/codexpilot-workflows.png", "/tmp/codexpilot-devices.png", "/tmp/codexpilot-hosts.png", "/tmp/codexpilot-notifications.png", "/tmp/codexpilot-connectivity.png", "/tmp/codexpilot-security.png", "/tmp/codexpilot-desktop.png"] }));
        server.close();
        return;
      }
      const viewports = [{ width: 320, height: 844 }, { width: 375, height: 844 }, { width: 390, height: 844 }, { width: 402, height: 844 }, { width: 414, height: 844 }, { width: 430, height: 844 }, { width: 390, height: 480, label: "keyboard-like" }, { width: 414, height: 500, label: "keyboard-like-tall" }, { width: 844, height: 390, label: "mobile-landscape" }, { width: 768, height: 1024, label: "tablet" }, { width: 1280, height: 900, label: "desktop" }];
      for (const viewport of viewports) {
        const output = await chromiumDom(["--headless=new", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage", "--disable-background-networking", "--hide-scrollbars", "--window-size=1400,1100", "--virtual-time-budget=12000", "--dump-dom", `http://127.0.0.1:${port}/responsive-fixture.html?width=${viewport.width}&height=${viewport.height}`]);
        const match = output.match(/<pre id="result">([\s\S]*?)<\/pre>/);
        if (!match) throw new Error(`No fixture result at ${viewport.width}x${viewport.height}`);
        const result = JSON.parse(match[1].replaceAll("&quot;", '"').replaceAll("&amp;", "&"));
        results.push({ ...viewport, ...result });
        if (!result.ok) throw new Error(`Responsive regression failed at ${viewport.width}x${viewport.height}: ${JSON.stringify(result)}`);
      }
      console.log(JSON.stringify({ browser: "Chromium", viewports: results }, null, 2));
      server.close();
    } catch (error) {
      server.close(() => { throw error; });
    }
  })();
});
