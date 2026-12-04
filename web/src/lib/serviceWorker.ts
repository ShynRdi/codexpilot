export type ServiceWorkerState = "unsupported" | "idle" | "registering" | "registered" | "failed";

export type ServiceWorkerSnapshot = {
  state: ServiceWorkerState;
  scope?: string;
  active: boolean;
  controller: boolean;
  errorName?: string;
  errorMessage?: string;
};

const EVENT = "codexpilot:service-worker";
let registrationPromise: Promise<ServiceWorkerRegistration> | null = null;
let snapshot: ServiceWorkerSnapshot = {
  state: "idle",
  active: false,
  controller: false,
};

function sanitizedError(error: unknown) {
  const name = error instanceof DOMException ? error.name : error instanceof Error ? error.name : "Error";
  const message = error instanceof Error ? error.message : "Service worker registration failed";
  return { errorName: name.slice(0, 80), errorMessage: message.replace(/[\r\n]+/g, " ").slice(0, 160) };
}

function publish(next: ServiceWorkerSnapshot) {
  snapshot = next;
  if (typeof window !== "undefined") window.dispatchEvent(new CustomEvent<ServiceWorkerSnapshot>(EVENT, { detail: next }));
}

function updateRegistration(registration: ServiceWorkerRegistration) {
  publish({
    state: "registered",
    scope: registration.scope,
    active: Boolean(registration.active),
    controller: Boolean(navigator.serviceWorker.controller),
  });
  registration.addEventListener("updatefound", () => {
    publish({
      state: "registered",
      scope: registration.scope,
      active: Boolean(registration.active),
      controller: Boolean(navigator.serviceWorker.controller),
    });
  });
  navigator.serviceWorker.addEventListener("controllerchange", () => {
    publish({ ...snapshot, controller: Boolean(navigator.serviceWorker.controller), active: Boolean(registration.active) });
  });
  return registration;
}

export function registerCodexPilotServiceWorker() {
  if (!("serviceWorker" in navigator)) {
    publish({ state: "unsupported", active: false, controller: false, errorMessage: "Service workers are unavailable." });
    return Promise.reject(new Error("Service workers are unavailable."));
  }
  if (registrationPromise) return registrationPromise;
  publish({ state: "registering", active: false, controller: Boolean(navigator.serviceWorker.controller) });
  registrationPromise = navigator.serviceWorker.register("/sw.js")
    .then(updateRegistration)
    .catch((error) => {
      registrationPromise = null;
      publish({ state: "failed", active: false, controller: Boolean(navigator.serviceWorker.controller), ...sanitizedError(error) });
      throw error;
    });
  return registrationPromise;
}

export function serviceWorkerSnapshot() { return snapshot; }

export function subscribeToServiceWorker(callback: (next: ServiceWorkerSnapshot) => void) {
  if (typeof window === "undefined") return () => undefined;
  const handler = (event: Event) => callback((event as CustomEvent<ServiceWorkerSnapshot>).detail);
  window.addEventListener(EVENT, handler);
  return () => window.removeEventListener(EVENT, handler);
}

export function serviceWorkerRegistration() {
  return registrationPromise || registerCodexPilotServiceWorker();
}
