import { ConversationMessage, SessionCapabilities, SessionRef } from "./sessionTypes";

type Json = Record<string, any>;

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(`/api${path}`, {
    credentials: "include",
    ...init,
    headers: { "Content-Type": "application/json", ...(init?.headers || {}) },
  });
  const payload = await response.json().catch(() => ({}));
  if (!response.ok) {
    const message = payload?.error?.message || payload?.error || `Request failed (${response.status})`;
    throw new Error(String(message));
  }
  return payload as T;
}

export interface SessionController {
  readonly ref: SessionRef;
  load(): Promise<{ messages: ConversationMessage[]; capabilities: SessionCapabilities }>;
  loadOlderMessages(cursor?: string): Promise<{ messages: ConversationMessage[]; cursor?: string }>;
  subscribe(onEvent: (event: Json) => void, onError: () => void): () => void;
  send(text: string): Promise<Json>;
  cancel(turnId: string): Promise<Json>;
  resume(): Promise<Json>;
  capabilities(): Promise<SessionCapabilities>;
  pendingPermissions(): Promise<Json[]>;
  respondPermission(permissionId: string, optionId?: string, cancel?: boolean): Promise<Json>;
}

function textFrom(value: unknown): string {
  if (typeof value === "string") return value;
  if (!value || typeof value !== "object") return "";
  const record = value as Json;
  return textFrom(record.text || record.content || record.message || record.output || record.delta);
}

function messageFrom(item: Json, index = 0): ConversationMessage {
  const role = item.role === "user" ? "user" : item.role === "tool" ? "tool" : "assistant";
  return { id: String(item.id || index), role, text: textFrom(item.content || item) };
}

export class CodexSessionController implements SessionController {
  constructor(public readonly ref: SessionRef) {}
  async load() {
    const data = await request<Json>(`/sessions/${encodeURIComponent(this.ref.nativeSessionId)}/history`);
    const messages = Array.isArray(data.items) ? data.items.map((item: Json, index: number) => messageFrom(item, index)) : [];
    return { messages, capabilities: {} };
  }
  async loadOlderMessages() { return this.load(); }
  subscribe(onEvent: (event: Json) => void, onError: () => void) {
    const protocol = location.protocol === "https:" ? "wss:" : "ws:";
    const socket = new WebSocket(`${protocol}//${location.host}/api/events/${encodeURIComponent(this.ref.nativeSessionId)}`);
    socket.onmessage = (event) => { try { onEvent(JSON.parse(event.data)); } catch { onError(); } };
    socket.onerror = onError;
    return () => socket.close();
  }
  async send(text: string) { return request<Json>(`/sessions/${encodeURIComponent(this.ref.nativeSessionId)}/turns`, { method: "POST", body: JSON.stringify({ text }) }); }
  async cancel(turnId: string) { return request<Json>(`/sessions/${encodeURIComponent(this.ref.nativeSessionId)}/turns/${encodeURIComponent(turnId)}/interrupt`, { method: "POST" }); }
  async resume() { return request<Json>(`/sessions/${encodeURIComponent(this.ref.nativeSessionId)}/resume`, { method: "POST" }); }
  async capabilities() { return {}; }
  async pendingPermissions() { return (await request<Json>(`/sessions/${encodeURIComponent(this.ref.nativeSessionId)}/approvals`)).items || []; }
  async respondPermission(permissionId: string, optionId?: string) { return request<Json>(`/sessions/${encodeURIComponent(this.ref.nativeSessionId)}/approvals/respond`, { method: "POST", body: JSON.stringify({ requestId: permissionId, decision: optionId || "cancel" }) }); }
}

export class AcpSessionController implements SessionController {
  constructor(public readonly ref: SessionRef) {}
  async snapshot() { return request<Json>(`/v2/sessions/${encodeURIComponent(this.ref.internalSessionId || "")}/snapshot`); }
  async load() {
    const snapshot = await this.snapshot();
    const messages = Array.isArray(snapshot.messages) ? snapshot.messages.map((item: Json) => messageFrom(item)) : [];
    return { messages, capabilities: snapshot.capabilities || {} };
  }
  async loadOlderMessages(cursor?: string) {
    const data = await request<Json>(`/v2/sessions/${encodeURIComponent(this.ref.internalSessionId || "")}/messages?after=${encodeURIComponent(cursor || "0")}&limit=100`);
    return { messages: (data.items || []).map((item: Json) => messageFrom(item)), cursor: data.nextCursor };
  }
  subscribe(onEvent: (event: Json) => void, onError: () => void) {
    const protocol = location.protocol === "https:" ? "wss:" : "ws:";
    const socket = new WebSocket(`${protocol}//${location.host}/api/v2/sessions/${encodeURIComponent(this.ref.internalSessionId || "")}/events`);
    socket.onmessage = (event) => { try { onEvent(JSON.parse(event.data)); } catch { onError(); } };
    socket.onerror = onError;
    return () => socket.close();
  }
  async send(text: string) { return request<Json>(`/v2/sessions/${encodeURIComponent(this.ref.internalSessionId || "")}/turns`, { method: "POST", body: JSON.stringify({ clientRequestId: crypto.randomUUID(), text, attachments: [] }) }); }
  async cancel(turnId: string) { return request<Json>(`/v2/sessions/${encodeURIComponent(this.ref.internalSessionId || "")}/turns/${encodeURIComponent(turnId)}/cancel`, { method: "POST" }); }
  async resume() { return request<Json>(`/v2/sessions/${encodeURIComponent(this.ref.internalSessionId || "")}/resume`, { method: "POST" }); }
  async capabilities() { return (await this.snapshot()).capabilities || {}; }
  async pendingPermissions() { return (await request<Json>(`/v2/sessions/${encodeURIComponent(this.ref.internalSessionId || "")}/permissions`)).items || []; }
  async respondPermission(permissionId: string, optionId?: string, cancel = false) { return request<Json>(`/v2/sessions/${encodeURIComponent(this.ref.internalSessionId || "")}/permissions/${encodeURIComponent(permissionId)}`, { method: "POST", body: JSON.stringify(cancel ? { cancel: true } : { optionId }) }); }
}

export function controllerFor(ref: SessionRef): SessionController {
  return ref.source === "acp" ? new AcpSessionController(ref) : new CodexSessionController(ref);
}

