const CACHE = "codexpilot-shell-v16";
const SHELL = ["/", "/manifest.webmanifest", "/icon-192.svg", "/icon-512.svg"];

self.addEventListener("install", (event) => {
  event.waitUntil(caches.open(CACHE).then((cache) => cache.addAll(SHELL)));
  self.skipWaiting();
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches.keys()
      .then((keys) => Promise.all(
        keys.filter((key) => key.startsWith("codexpilot-shell-") && key !== CACHE)
          .map((key) => caches.delete(key))
      ))
      .then(() => self.clients.claim())
  );
});

self.addEventListener("fetch", (event) => {
  const request = event.request;
  const url = new URL(request.url);
  if (request.method !== "GET" || url.origin !== self.location.origin ||
      url.pathname.startsWith("/api/") || url.pathname === "/healthz" ||
      url.pathname === "/RELEASE_ID") return;
  event.respondWith(
    fetch(request).then((response) => {
      if (response.ok) {
        const copy = response.clone();
        event.waitUntil(caches.open(CACHE).then((cache) => cache.put(request, copy)).catch(() => {}));
      }
      return response;
    }).catch(async () => (await caches.match(request)) ||
      (request.mode === "navigate" ? await caches.match("/") : undefined) || Response.error()),
  );
});

self.addEventListener("push", (event) => {
  const allowed = {
    completed: "Codex task completed.",
    failed: "Codex needs your attention.",
    approval: "Codex needs your attention.",
    goal: "Codex goal completed.",
    usage: "Account usage is approaching its configured warning threshold.",
    test: "CodexPilot test notification."
  };
  let kind;
  try { kind = JSON.parse(event.data?.text() || "{}").kind; } catch { return; }
  const body = typeof kind === "string" ? allowed[kind] : undefined;
  if (!body) return;
  event.waitUntil(self.registration.showNotification("CodexPilot", {
    body,
    tag: `codexpilot-${kind}`,
    data: { path: "/" },
    icon: "/icon-192.svg",
    badge: "/icon-192.svg"
  }));
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil(clients.matchAll({ type: "window", includeUncontrolled: true }).then((windows) => {
    const current = windows.find((window) => window.url.startsWith(self.location.origin));
    if (current) return current.focus();
    return clients.openWindow(new URL("/", self.location.origin).toString());
  }));
});
