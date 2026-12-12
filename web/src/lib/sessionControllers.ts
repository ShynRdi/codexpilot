import {
  ConversationEvent, ConversationMessage, ConversationSnapshot, Json, PendingPermission,
  PermissionOption, SessionCapabilities, SessionRef,
} from "./sessionTypes";
import { decodeApiError, notifyAuthenticationLoss } from "./apiError";

export type StreamHandlers = {
  onEvent: (event: ConversationEvent) => void;
  onState?: (state: "connecting" | "connected" | "closed") => void;
  onError?: () => void;
};

function record(value: unknown): Json { return value && typeof value === "object" && !Array.isArray(value) ? value as Json : {}; }
function textFrom(value: unknown): string {
  if (typeof value === "string") {
    const trimmed = value.trim();
    if ((trimmed.startsWith("{") || trimmed.startsWith("["))) {
      try { return textFrom(JSON.parse(trimmed) as unknown); } catch { /* ordinary message text */ }
    }
    return value;
  }
  if (Array.isArray(value)) return value.map(textFrom).filter(Boolean).join("\n");
  if (!value || typeof value !== "object") return "";
  const item = record(value);
  return textFrom(item.text ?? item.content ?? item.message ?? item.output ?? item.delta ?? item.value);
}
function messageFrom(item: unknown, index = 0): ConversationMessage {
  const value = record(item);
  const role = value.role === "user" ? "user" : value.role === "tool" ? "tool" : "assistant";
  return { id: String(value.id ?? value.nativeItemId ?? value.native_item_id ?? `message-${index}`), role, text: textFrom(value.contentJson ?? value.content_json ?? value.content ?? value.message ?? value), state: value.state === "unknown" ? "unknown" : "complete", clientRequestId: typeof value.clientRequestId === "string" ? value.clientRequestId : undefined, toolCallId: typeof value.toolCallId === "string" ? value.toolCallId : undefined };
}
function permissionFrom(item: unknown, fallbackAgent = ""): PendingPermission {
  const value = record(item);
  const options = Array.isArray(value.options) ? value.options.map((raw): PermissionOption => { const option = record(raw); return { optionId: String(option.optionId ?? option.id ?? ""), label: String(option.name ?? option.label ?? option.optionId ?? option.id ?? "Option"), description: typeof option.description === "string" ? option.description : undefined }; }).filter((option) => option.optionId) : [];
  const state = value.state === "resolved" || value.state === "unknown" || value.state === "failed" || value.state === "expired" ? value.state : "pending";
  return { id: String(value.id ?? value.permissionId ?? value.requestId ?? "permission"), sessionId: typeof value.sessionId === "string" ? value.sessionId : undefined, turnId: typeof value.turnId === "string" ? value.turnId : undefined, runtimeGeneration: typeof value.runtimeGeneration === "string" ? value.runtimeGeneration : undefined, requestId: typeof value.requestId === "string" || typeof value.requestId === "number" ? value.requestId : undefined, agent: typeof value.agent === "string" ? value.agent : fallbackAgent || undefined, action: typeof value.action === "string" ? value.action : undefined, toolCall: record(value.toolCall), options, expiresAt: typeof value.expiresAt === "number" ? value.expiresAt : undefined, state };
}
function capabilities(value: unknown): SessionCapabilities {
  const root = record(value);
  const instance = record(root.instance);
  const provider = record(root.provider);
  return record(provider.capabilities ?? instance.capabilities ?? root.capabilities ?? value);
}
function socketUrl(path: string) { const protocol = location.protocol === "https:" ? "wss:" : "ws:"; return `${protocol}//${location.host}/api${path}`; }

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(`/api${path}`, { credentials: "include", ...init, headers: { "Content-Type": "application/json", ...(init?.headers || {}) } });
  const payload: unknown = await response.json().catch(() => ({}));
  if (!response.ok) { notifyAuthenticationLoss(response.status); throw decodeApiError(response.status, payload); }
  return payload as T;
}

export interface SessionController {
  readonly ref: SessionRef;
  load(signal?: AbortSignal): Promise<ConversationSnapshot>;
  loadOlderMessages(cursor?: string, signal?: AbortSignal): Promise<{ messages: ConversationMessage[]; cursor?: string; hasOlder: boolean }>;
  subscribe(after: number, handlers: StreamHandlers): () => void;
  send(text: string): Promise<Json>;
  cancel(turnId: string): Promise<Json>;
  resume(): Promise<Json>;
  capabilities(): Promise<SessionCapabilities>;
  pendingPermissions(): Promise<PendingPermission[]>;
  respondPermission(permissionId: string, optionId?: string, cancel?: boolean): Promise<Json>;
}

export class CodexSessionController implements SessionController {
  constructor(public readonly ref: SessionRef) {}
  async load(signal?: AbortSignal): Promise<ConversationSnapshot> { const data = await request<Json>(`/sessions/${encodeURIComponent(this.ref.nativeSessionId)}/history`, { signal }); const items = Array.isArray(data.items) ? data.items : []; return { messages: items.map((item, index) => messageFrom(item, index)).reverse(), pendingPermissions: [], capabilities: {}, lastEventSequence: 0, hasOlder: false }; }
  async loadOlderMessages(_cursor?: string, signal?: AbortSignal) { const snapshot = await this.load(signal); return { messages: snapshot.messages, hasOlder: false }; }
  subscribe(_after: number, handlers: StreamHandlers) { const socket = new WebSocket(socketUrl(`/events/${encodeURIComponent(this.ref.nativeSessionId)}`)); handlers.onState?.("connecting"); socket.onopen = () => handlers.onState?.("connected"); socket.onmessage = (event) => { try { handlers.onEvent(JSON.parse(String(event.data)) as ConversationEvent); } catch { handlers.onError?.(); } }; socket.onerror = () => handlers.onError?.(); socket.onclose = () => handlers.onState?.("closed"); return () => { socket.onclose = null; socket.close(); }; }
  async send(text: string) { return request<Json>(`/sessions/${encodeURIComponent(this.ref.nativeSessionId)}/turns`, { method: "POST", body: JSON.stringify({ text }) }); }
  async cancel(turnId: string) { return request<Json>(`/sessions/${encodeURIComponent(this.ref.nativeSessionId)}/turns/${encodeURIComponent(turnId)}/interrupt`, { method: "POST" }); }
  async resume() { return request<Json>(`/sessions/${encodeURIComponent(this.ref.nativeSessionId)}/resume`, { method: "POST" }); }
  async capabilities() { return {}; }
  async pendingPermissions() { const data = await request<Json>(`/sessions/${encodeURIComponent(this.ref.nativeSessionId)}/approvals`); return (Array.isArray(data.items) ? data.items : []).map((item) => permissionFrom(item)); }
  async respondPermission(permissionId: string, optionId?: string) { return request<Json>(`/sessions/${encodeURIComponent(this.ref.nativeSessionId)}/approvals/respond`, { method: "POST", body: JSON.stringify({ requestId: permissionId, decision: optionId || "cancel" }) }); }
}

export class AcpSessionController implements SessionController {
  constructor(public readonly ref: SessionRef) {}
  private id() { return encodeURIComponent(this.ref.internalSessionId || ""); }
  async snapshot(signal?: AbortSignal): Promise<ConversationSnapshot> { const data = await request<Json>(`/v2/sessions/${this.id()}/snapshot`, { signal }); const session = record(data.session); const rawMessages = Array.isArray(data.messages) ? data.messages : []; const permissions = Array.isArray(data.pendingPermissions) ? data.pendingPermissions : []; const fallbackAgent = typeof session.displayName === "string" ? session.displayName : ""; return { session, messages: rawMessages.map((item, index) => messageFrom(item, index)), activeTurn: data.activeTurn && typeof data.activeTurn === "object" ? record(data.activeTurn) : null, latestTurn: data.latestTurn && typeof data.latestTurn === "object" ? record(data.latestTurn) : null, pendingPermissions: permissions.map((item) => permissionFrom(item, fallbackAgent)), capabilities: capabilities(data.capabilities), lastEventSequence: typeof data.lastEventSequence === "number" ? data.lastEventSequence : 0, runtimeAvailable: data.runtimeAvailable === true, olderCursor: typeof data.olderCursor === "string" ? data.olderCursor : undefined, hasOlder: data.hasOlder === true }; }
  async load(signal?: AbortSignal) { return this.snapshot(signal); }
  async loadOlderMessages(cursor?: string, signal?: AbortSignal) { const data = await request<Json>(`/v2/sessions/${this.id()}/messages?before=${encodeURIComponent(cursor || "")}&limit=100`, { signal }); const items = Array.isArray(data.items) ? data.items : []; return { messages: items.map((item, index) => messageFrom(item, index)), cursor: typeof data.olderCursor === "string" ? data.olderCursor : undefined, hasOlder: data.hasOlder === true }; }
  subscribe(after: number, handlers: StreamHandlers) { const socket = new WebSocket(`${socketUrl(`/v2/sessions/${this.id()}/events`)}?after=${encodeURIComponent(String(after))}`); handlers.onState?.("connecting"); socket.onopen = () => handlers.onState?.("connected"); socket.onmessage = (event) => { try { handlers.onEvent(JSON.parse(String(event.data)) as ConversationEvent); } catch { handlers.onError?.(); } }; socket.onerror = () => handlers.onError?.(); socket.onclose = () => handlers.onState?.("closed"); return () => { socket.onclose = null; socket.close(); }; }
  async send(text: string) { const clientRequestId = crypto.randomUUID(); const result = await request<Json>(`/v2/sessions/${this.id()}/turns`, { method: "POST", body: JSON.stringify({ clientRequestId, text, attachments: [] }) }); return { ...result, clientRequestId }; }
  async cancel(turnId: string) { return request<Json>(`/v2/sessions/${this.id()}/turns/${encodeURIComponent(turnId)}/cancel`, { method: "POST" }); }
  async resume() { return request<Json>(`/v2/sessions/${this.id()}/resume`, { method: "POST" }); }
  async capabilities() { return (await this.snapshot()).capabilities; }
  async pendingPermissions() { const data = await request<Json>(`/v2/sessions/${this.id()}/permissions`); return (Array.isArray(data.items) ? data.items : []).map((item) => permissionFrom(item)); }
  async respondPermission(permissionId: string, optionId?: string, cancel = false) { return request<Json>(`/v2/sessions/${this.id()}/permissions/${encodeURIComponent(permissionId)}`, { method: "POST", body: JSON.stringify(cancel ? { cancel: true } : { optionId }) }); }
}

const controllerCache = new Map<string, SessionController>();
export function controllerFor(ref: SessionRef): SessionController { const cached = controllerCache.get(ref.key); if (cached) return cached; const controller = ref.source === "acp" ? new AcpSessionController(ref) : new CodexSessionController(ref); controllerCache.set(ref.key, controller); return controller; }
