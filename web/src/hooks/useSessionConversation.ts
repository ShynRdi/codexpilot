import { useCallback, useEffect, useMemo, useReducer, useRef } from "react";
import { controllerFor, SessionController } from "../lib/sessionControllers";
import {
  ConversationEvent, ConversationMessage, ConversationSnapshot, ConversationState, Json, PendingPermission,
  SessionRef, ToolActivity,
} from "../lib/sessionTypes";

const terminalTurns = new Set(["turn.completed", "turn.failed", "turn.cancelled", "turn.unknown"]);
const initialState: ConversationState = {
  messageById: {}, messageOrder: [], activeTurnId: "", pendingPermissions: {}, toolActivity: {}, toolOrder: [],
  capabilities: {}, lastSequence: 0, connection: "connecting", pagination: { loadingOlder: false, hasOlder: false },
  submission: "idle", loading: true, error: "", notice: "", resumeAvailable: false,
};

type Action =
  | { type: "reset" }
  | { type: "snapshot"; snapshot: ConversationSnapshot }
  | { type: "older"; messages: ConversationMessage[]; cursor?: string; hasOlder: boolean }
  | { type: "older-start" }
  | { type: "event"; event: ConversationEvent }
  | { type: "connection"; value: ConversationState["connection"] }
  | { type: "error"; message: string }
  | { type: "submission"; value: ConversationState["submission"] }
  | { type: "accepted"; turnId: string; message?: ConversationMessage }
  | { type: "permission"; id: string; value: Partial<PendingPermission> }
  | { type: "permission-error"; id: string; message: string }
  | { type: "notice"; message: string };

function payload(event: ConversationEvent): Json { return event.payload || {}; }
function stringValue(value: unknown): string { return typeof value === "string" || typeof value === "number" ? String(value) : ""; }
function providerError(body: Json): string {
  const code = stringValue(body.code);
  const message = stringValue(body.message) || "The provider could not complete this turn.";
  const retryAfter = typeof body.retryAfterSeconds === "number" ? ` Retry after ${body.retryAfterSeconds} seconds.` : "";
  if (code === "AUTHENTICATION_REQUIRED") return `${message} Authenticate with the provider, then resume this session.`;
  if (code === "RATE_LIMITED") return `${message}${retryAfter} CodexPilot will not retry automatically.`;
  return `${message}${retryAfter}`;
}
function messageFromEvent(event: ConversationEvent): ConversationMessage | null {
  const body = payload(event);
  const raw = body.message && typeof body.message === "object" ? body.message as Json : body;
  const id = stringValue(body.messageId ?? raw.id ?? body.itemId) || (event.turnId ? `assistant-${event.turnId}` : "");
  const text = stringValue(raw.text ?? raw.content ?? body.text ?? body.delta);
  if (!id) return null;
  return { id, role: raw.role === "user" ? "user" : raw.role === "tool" ? "tool" : "assistant", text, state: event.kind === "message.completed" ? "complete" : "streaming", toolCallId: stringValue(body.toolCallId ?? raw.toolCallId) || undefined };
}
function toolFromEvent(event: ConversationEvent): ToolActivity | null {
  const body = payload(event);
  const toolCall = body.toolCall && typeof body.toolCall === "object" ? body.toolCall as Json : {};
  const id = stringValue(body.toolCallId ?? body.id ?? body.tool_call_id);
  if (!id) return null;
  const state = event.kind === "tool.completed" ? "completed" : event.kind === "tool.started" ? "started" : event.kind === "tool.updated" ? "updated" : "unknown";
  return { id, title: stringValue(body.title ?? body.name ?? toolCall.title ?? toolCall.name ?? body.kind) || "Tool activity", state, detail: stringValue(body.detail ?? body.status ?? body.output ?? body.result), payload: body };
}
function permissionFromEvent(event: ConversationEvent): PendingPermission | null {
  const body = payload(event);
  const raw = body.permission && typeof body.permission === "object" ? body.permission as Json : body;
  const id = stringValue(body.permissionId ?? body.id ?? body.requestId ?? raw.permissionId ?? raw.requestId);
  if (!id) return null;
  const options = Array.isArray(raw.options) ? raw.options.map((option) => {
    const value = option && typeof option === "object" ? option as Json : {};
    return { optionId: stringValue(value.optionId ?? value.id), label: stringValue(value.label ?? value.name ?? value.optionId ?? value.id) || "Option", description: stringValue(value.description) || undefined };
  }).filter((option) => option.optionId) : [];
  const toolCall = raw.toolCall && typeof raw.toolCall === "object" ? raw.toolCall as Json : undefined;
  return { id, sessionId: stringValue(raw.sessionId) || undefined, turnId: stringValue(raw.turnId ?? event.turnId) || undefined, runtimeGeneration: stringValue(raw.runtimeGeneration) || undefined, requestId: typeof raw.requestId === "string" || typeof raw.requestId === "number" ? raw.requestId : undefined, agent: stringValue(raw.agent) || undefined, action: stringValue(raw.action) || (toolCall ? stringValue(toolCall.title ?? toolCall.name) : undefined), toolCall, options, expiresAt: typeof raw.expiresAt === "number" ? raw.expiresAt : undefined, state: "pending" };
}
function putMessage(state: ConversationState, message: ConversationMessage): ConversationState {
  const existing = state.messageById[message.id];
  if (!existing) return { ...state, messageById: { ...state.messageById, [message.id]: message }, messageOrder: [...state.messageOrder, message.id] };
  return { ...state, messageById: { ...state.messageById, [message.id]: { ...existing, ...message } } };
}
function applyEvent(state: ConversationState, event: ConversationEvent): ConversationState {
  if (typeof event.sequence === "number" && event.sequence <= state.lastSequence) return state;
  let next = { ...state, lastSequence: typeof event.sequence === "number" ? event.sequence : state.lastSequence };
  if (event.kind === "event.gap") return { ...next, notice: "Some live events are unavailable. Reloading the authoritative conversation…" };
  if (event.kind === "message.created") { const message = messageFromEvent(event); return message ? putMessage(next, message) : next; }
  if (event.kind === "message.delta") {
    const message = messageFromEvent(event); if (!message) return next;
    const existing = next.messageById[message.id];
    if (!existing) return putMessage(next, message);
    const delta = message.text;
    return { ...next, messageById: { ...next.messageById, [message.id]: { ...existing, text: existing.text + delta, state: "streaming" } } };
  }
  if (event.kind === "message.completed") { const message = messageFromEvent(event); if (!message) return next; const existing = next.messageById[message.id]; return existing ? { ...next, messageById: { ...next.messageById, [message.id]: { ...existing, state: "complete", text: message.text || existing.text } } } : putMessage(next, { ...message, state: "complete" }); }
  if (event.kind.startsWith("tool.")) { const tool = toolFromEvent(event); if (!tool) return next; const previous = next.toolActivity[tool.id]; const merged: ToolActivity = previous ? { ...previous, ...tool, title: tool.title === "Tool activity" ? previous.title : tool.title, detail: tool.detail || previous.detail, payload: { ...previous.payload, ...tool.payload } } : tool; return { ...next, toolActivity: { ...next.toolActivity, [tool.id]: merged }, toolOrder: previous ? next.toolOrder : [...next.toolOrder, tool.id] }; }
  if (event.kind === "permission.requested") { const permission = permissionFromEvent(event); if (!permission) return next; const toolCall = permission.toolCall && typeof permission.toolCall === "object" ? permission.toolCall as Json : {}; const toolId = stringValue(toolCall.toolCallId ?? toolCall.id); const existingTool = toolId ? next.toolActivity[toolId] : undefined; const tool = toolId ? { id: toolId, title: stringValue(toolCall.title ?? toolCall.name) || existingTool?.title || "Tool activity", state: "started" as const, detail: stringValue(toolCall.description) || existingTool?.detail, payload: toolCall } : undefined; return { ...next, pendingPermissions: { ...next.pendingPermissions, [permission.id]: permission }, activeTurnId: stringValue(permission.turnId ?? event.turnId) || next.activeTurnId, toolActivity: tool ? { ...next.toolActivity, [tool.id]: existingTool ? { ...existingTool, ...tool } : tool } : next.toolActivity, toolOrder: tool && !existingTool ? [...next.toolOrder, tool.id] : next.toolOrder }; }
  if (event.kind === "permission.resolved") { const id = stringValue(payload(event).permissionId ?? payload(event).id); const current = next.pendingPermissions[id]; return current ? { ...next, pendingPermissions: { ...next.pendingPermissions, [id]: { ...current, state: "resolved" } } } : next; }
  if (event.kind === "turn.started" || event.kind === "turn.cancelling") return { ...next, activeTurnId: stringValue(event.turnId) || next.activeTurnId, activeTurn: payload(event) };
  if (terminalTurns.has(event.kind)) {
    const finished = { ...(next.activeTurn || {}), ...(payload(event)), id: event.turnId, state: event.kind.slice("turn.".length) };
    const pendingPermissions = { ...next.pendingPermissions };
    for (const [id, permission] of Object.entries(pendingPermissions)) {
      if (permission.turnId === event.turnId && permission.state === "pending") {
        pendingPermissions[id] = { ...permission, state: "expired" };
      }
    }
    return {
      ...next,
      activeTurnId: "",
      activeTurn: undefined,
      latestTurn: finished,
      pendingPermissions,
      submission: "idle",
      error: event.kind === "turn.failed" || event.kind === "turn.unknown" ? providerError(payload(event)) : next.error,
      notice: event.kind === "turn.cancelled" ? "Turn cancelled by the operator." : next.notice,
    };
  }
  if (event.kind === "session.updated") {
    const sessionState = stringValue(payload(event).state) || next.sessionState;
    if (sessionState === "disconnected") return { ...next, sessionState, resumeAvailable: true, runtimeAvailable: false, connection: "unavailable" };
    return { ...next, sessionState, resumeAvailable: false };
  }
  if (event.kind === "connection.changed") { const stateValue = stringValue(payload(event).state); return { ...next, connection: stateValue === "connected" ? "connected" : stateValue === "reconnecting" ? "reconnecting" : "disconnected" }; }
  return next;
}

function reducer(state: ConversationState, action: Action): ConversationState {
  switch (action.type) {
    case "reset": return initialState;
    case "snapshot": {
      const byId: Record<string, ConversationMessage> = {}; const order: string[] = [];
      action.snapshot.messages.forEach((message) => { if (!byId[message.id]) order.push(message.id); byId[message.id] = message; });
      const permissions: Record<string, PendingPermission> = {}; action.snapshot.pendingPermissions.forEach((permission) => { permissions[permission.id] = permission; });
      const activeTurn = action.snapshot.activeTurn || undefined;
      const sessionState = stringValue(action.snapshot.session?.state);
      const runtimeAvailable = action.snapshot.runtimeAvailable !== false;
      const failure = action.snapshot.latestTurn?.failure;
      const error = !activeTurn && failure && typeof failure === "object" ? providerError(failure as Json) : "";
      return { ...state, messageById: byId, messageOrder: order, activeTurn, activeTurnId: stringValue(activeTurn?.id ?? activeTurn?.turnId), latestTurn: action.snapshot.latestTurn || undefined, pendingPermissions: permissions, capabilities: action.snapshot.capabilities, lastSequence: action.snapshot.lastEventSequence, connection: runtimeAvailable ? "connecting" : "unavailable", loading: false, error, notice: "", runtimeAvailable, resumeAvailable: !runtimeAvailable || sessionState === "disconnected" || sessionState === "stored", sessionState, pagination: { ...state.pagination, hasOlder: action.snapshot.hasOlder, cursor: action.snapshot.olderCursor || undefined } };
    }
    case "older-start": return { ...state, pagination: { ...state.pagination, loadingOlder: true } };
    case "older": { const byId = { ...state.messageById }; const ids = action.messages.filter((message) => !byId[message.id]).map((message) => { byId[message.id] = message; return message.id; }); return { ...state, messageById: byId, messageOrder: [...ids, ...state.messageOrder], pagination: { cursor: action.cursor, hasOlder: action.hasOlder, loadingOlder: false } }; }
    case "event": return { ...applyEvent(state, action.event), loading: false };
    case "connection": return { ...state, connection: action.value };
    case "error": return { ...state, loading: false, error: action.message };
    case "submission": return { ...state, submission: action.value };
    case "accepted": {
      const message = action.message && !state.messageById[action.message.id] ? putMessage(state, action.message) : state;
      if (state.latestTurn?.id === action.turnId) return { ...message, submission: "idle" };
      return { ...message, activeTurnId: action.turnId || message.activeTurnId, submission: "idle" };
    }
    case "permission": { const current = state.pendingPermissions[action.id]; if (!current) return state; return { ...state, pendingPermissions: { ...state.pendingPermissions, [action.id]: { ...current, ...action.value } } }; }
    case "permission-error": { const current = state.pendingPermissions[action.id]; return current ? { ...state, pendingPermissions: { ...state.pendingPermissions, [action.id]: { ...current, state: "failed", error: action.message } }, error: action.message } : { ...state, error: action.message }; }
    case "notice": return { ...state, notice: action.message };
  }
}

function expectedNativeId(ref: SessionRef) { return ref.internalSessionId || ref.nativeSessionId; }

export function useSessionConversation(ref: SessionRef | null) {
  const stableKey = ref?.key || "none";
  const controller = useMemo<SessionController | null>(() => ref ? controllerFor(ref) : null, [stableKey]);
  const [state, dispatch] = useReducer(reducer, initialState);
  const generation = useRef(0);
  const sending = useRef<number | null>(null);
  const refresh = useRef<(() => Promise<void>) | null>(null);
  const streamStop = useRef<(() => void) | null>(null);
  const reconnectTimer = useRef<number | null>(null);
  useEffect(() => {
    generation.current += 1;
    const currentGeneration = generation.current;
    streamStop.current?.(); streamStop.current = null;
    if (reconnectTimer.current) window.clearTimeout(reconnectTimer.current);
    reconnectTimer.current = null;
    dispatch({ type: "reset" });
    if (!controller || !ref) return;
    const abort = new AbortController(); let disposed = false; let retries = 0; let latestSequence = 0;
    let reload: Promise<void> | null = null;
    const accept = (event: ConversationEvent) => {
      if (disposed || currentGeneration !== generation.current) return;
      if (event.sessionId && event.sessionId !== expectedNativeId(ref)) return;
      if (event.kind === "event.gap") { dispatch({ type: "event", event }); void reloadAndConnect(); return; }
      if (typeof event.sequence === "number") latestSequence = Math.max(latestSequence, event.sequence);
      dispatch({ type: "event", event });
    };
    const connect = (after: number) => {
      if (disposed) return;
      latestSequence = Math.max(latestSequence, after);
      streamStop.current = controller.subscribe(after, { onEvent: accept, onState: (value) => { if (value === "connected") { retries = 0; dispatch({ type: "connection", value: "connected" }); } else if (value === "closed" && !disposed) scheduleReconnect(); }, onError: () => { if (!disposed) { dispatch({ type: "connection", value: "reconnecting" }); scheduleReconnect(); } } });
    };
    const scheduleReconnect = () => { if (disposed || reconnectTimer.current) return; streamStop.current?.(); streamStop.current = null; retries += 1; const delay = Math.min(15000, 500 * (2 ** Math.min(retries, 5))) + Math.floor(Math.random() * 250); reconnectTimer.current = window.setTimeout(() => { reconnectTimer.current = null; dispatch({ type: "connection", value: "reconnecting" }); connect(latestSequence); }, delay); };
    const reloadAndConnect = () => {
      if (reload) return reload;
      streamStop.current?.();
      streamStop.current = null;
      if (reconnectTimer.current) window.clearTimeout(reconnectTimer.current);
      reconnectTimer.current = null;
      reload = controller.load(abort.signal).then((snapshot) => {
        if (disposed) return;
        latestSequence = snapshot.lastEventSequence;
        dispatch({ type: "snapshot", snapshot });
        if (snapshot.runtimeAvailable !== false) connect(latestSequence);
      }).catch((error: unknown) => {
        if (!disposed) dispatch({ type: "error", message: error instanceof Error ? error.message : "Conversation unavailable" });
      }).finally(() => { reload = null; });
      return reload;
    };
    refresh.current = reloadAndConnect;
    void reloadAndConnect();
    return () => { disposed = true; refresh.current = null; abort.abort(); streamStop.current?.(); streamStop.current = null; if (reconnectTimer.current) window.clearTimeout(reconnectTimer.current); };
    // The stable key is intentional: periodic catalog refreshes must not rebuild this conversation.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [controller, stableKey]);

  const send = useCallback(async (text: string) => {
    const currentGeneration = generation.current;
    if (!controller || state.submission !== "idle" || sending.current === currentGeneration) {
      throw new Error("A turn is already being submitted");
    }
    sending.current = currentGeneration;
    dispatch({ type: "submission", value: "submitting" });
    dispatch({ type: "error", message: "" });
    try {
      if (state.resumeAvailable) {
        await controller.resume();
        if (generation.current !== currentGeneration) throw new Error("Session changed during recovery");
        await refresh.current?.();
      }
      if (generation.current !== currentGeneration) throw new Error("Session changed before submission");
      const body = await controller.send(text);
      if (generation.current === currentGeneration) {
        const turnId = stringValue(body.turnId ?? body.id);
        const clientRequestId = stringValue(body.clientRequestId);
        const messageId = stringValue(body.userMessageId ?? body.messageId);
        const message = messageId ? { id: messageId, role: "user" as const, text, state: "complete" as const, clientRequestId } : undefined;
        dispatch({ type: "accepted", turnId, message });
      }
      return body;
    } catch (error: unknown) {
      if (generation.current === currentGeneration) {
        dispatch({ type: "submission", value: "idle" });
        dispatch({ type: "error", message: error instanceof Error ? error.message : "Prompt rejected" });
      }
      throw error;
    } finally {
      if (sending.current === currentGeneration) sending.current = null;
    }
  }, [controller, state.submission, state.resumeAvailable]);
  const cancel = useCallback(async (turnId = state.activeTurnId) => { if (!controller || !turnId || state.capabilities.cancellation === false) return; try { await controller.cancel(turnId); } catch (error: unknown) { dispatch({ type: "error", message: error instanceof Error ? error.message : "Cancellation could not be requested" }); throw error; } }, [controller, state.activeTurnId, state.capabilities]);
  const resume = useCallback(async () => {
    if (!controller) return;
    const reload = refresh.current;
    try {
      await controller.resume();
      if (reload === refresh.current) await reload?.();
    } catch (error: unknown) {
      if (reload === refresh.current) dispatch({ type: "error", message: error instanceof Error ? error.message : "Resume is unavailable" });
      throw error;
    }
  }, [controller]);
  const loadOlderMessages = useCallback(async () => { if (!controller || state.pagination.loadingOlder || !state.pagination.hasOlder) return; dispatch({ type: "older-start" }); try { const page = await controller.loadOlderMessages(state.pagination.cursor); dispatch({ type: "older", messages: page.messages, cursor: page.cursor, hasOlder: page.hasOlder }); } catch (error: unknown) { dispatch({ type: "error", message: error instanceof Error ? error.message : "Older messages unavailable" }); dispatch({ type: "older", messages: [], cursor: state.pagination.cursor, hasOlder: true }); } }, [controller, state.pagination]);
  const respondPermission = useCallback(async (permissionId: string, optionId?: string, cancelDecision = false) => { if (!controller) return; dispatch({ type: "permission", id: permissionId, value: { state: "submitting", error: undefined } }); try { await controller.respondPermission(permissionId, optionId, cancelDecision); dispatch({ type: "permission", id: permissionId, value: { state: "resolved" } }); } catch (error: unknown) { dispatch({ type: "permission-error", id: permissionId, message: error instanceof Error ? error.message : "Permission decision failed" }); } }, [controller]);
  return { ...state, messages: state.messageOrder.map((id) => state.messageById[id]), permissions: Object.values(state.pendingPermissions), tools: state.toolOrder.map((id) => state.toolActivity[id]), controller, send, cancel, resume, loadOlderMessages, respondPermission };
}
