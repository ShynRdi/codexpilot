import { useCallback, useEffect, useRef, useState } from "react";
import { sessionKey, Json, SessionRef } from "../lib/sessionTypes";
import { decodeApiError, errorMessage, notifyAuthenticationLoss } from "../lib/apiError";

type ProviderState = { loading: boolean; error: string; loaded: boolean };
const emptyProviderState: ProviderState = { loading: false, error: "", loaded: false };

function value(value: unknown): string { return typeof value === "string" || typeof value === "number" ? String(value) : ""; }
function asRecord(value: unknown): Json { return value && typeof value === "object" && !Array.isArray(value) ? value as Json : {}; }
async function getJson(path: string, signal: AbortSignal): Promise<Json> {
  const response = await fetch(path, { credentials: "include", signal });
  const payload: unknown = await response.json().catch(() => ({}));
  if (!response.ok) { notifyAuthenticationLoss(response.status); throw decodeApiError(response.status, payload); }
  return asRecord(payload);
}

function codexSessions(data: Json): SessionRef[] {
  const result: SessionRef[] = [];
  const workspaces = asRecord(data.workspaces);
  Object.entries(workspaces).forEach(([workspace, rows]) => {
    if (!Array.isArray(rows)) return;
    rows.forEach((raw) => { const row = asRecord(raw); const thread = asRecord(row.thread); const native = value(thread.id); if (native) result.push({ key: sessionKey("codex", "codex", "local-daemon", native), source: "codex", providerId: "codex", instanceId: "local-daemon", nativeSessionId: native, workspace, title: value(thread.name) || undefined, displayName: "OpenAI Codex" }); });
  });
  return result;
}

function acpSessions(data: Json): SessionRef[] {
  const items = Array.isArray(data.items) ? data.items : [];
  return items.map((raw) => { const row = asRecord(raw); const providerId = value(row.providerId); const instanceId = value(row.instanceId); const nativeSessionId = value(row.nativeSessionId); return { key: sessionKey("acp", providerId, instanceId, nativeSessionId), source: "acp" as const, providerId, instanceId, nativeSessionId, internalSessionId: value(row.internalSessionId ?? row.id), displayName: value(row.displayName) || undefined, workspace: value(row.workspace), title: value(row.title) || undefined, state: value(row.state) || undefined }; }).filter((session) => session.internalSessionId && session.providerId && session.instanceId && session.nativeSessionId);
}

async function allAcpSessions(signal: AbortSignal): Promise<SessionRef[]> {
  const result: SessionRef[] = []; let cursor = ""; let pages = 0;
  do {
    const suffix = cursor ? `&cursor=${encodeURIComponent(cursor)}` : "";
    const data = await getJson(`/api/v2/sessions?limit=100${suffix}`, signal);
    result.push(...acpSessions(data));
    const next = value(data.nextCursor); cursor = next; pages += 1;
    if (pages >= 100 && cursor) throw new Error("Session catalog pagination exceeded its safety bound");
  } while (cursor);
  return result;
}

export function useUnifiedSessions(authorized: boolean) {
  const [sessions, setSessions] = useState<SessionRef[]>([]);
  const [loading, setLoading] = useState(false);
  const [errors, setErrors] = useState<string[]>([]);
  const [providerStates, setProviderStates] = useState<{ codex: ProviderState; acp: ProviderState }>({ codex: emptyProviderState, acp: emptyProviderState });
  const requestRef = useRef<AbortController | null>(null);
  useEffect(() => { if (!authorized) { requestRef.current?.abort(); setSessions([]); setErrors([]); setProviderStates({ codex: emptyProviderState, acp: emptyProviderState }); setLoading(false); } }, [authorized]);
  const refresh = useCallback(async () => {
    if (!authorized) return;
    requestRef.current?.abort();
    const abort = new AbortController(); requestRef.current = abort;
    setLoading(true);
    setProviderStates((current) => ({ codex: { ...current.codex, loading: true, error: "" }, acp: { ...current.acp, loading: true, error: "" } }));
    const [codexResult, acpResult] = await Promise.allSettled([getJson("/api/sessions", abort.signal), allAcpSessions(abort.signal)]);
    if (abort.signal.aborted) return;
    const next = new Map<string, SessionRef>(); const nextErrors: string[] = [];
    let codexState: ProviderState; let acpState: ProviderState;
    if (codexResult.status === "fulfilled") { codexState = { loading: false, error: "", loaded: true }; codexSessions(codexResult.value).forEach((session) => next.set(session.key, session)); } else { codexState = { loading: false, error: errorMessage(codexResult.reason, "Native Codex sessions could not be loaded"), loaded: false }; nextErrors.push("Native Codex sessions could not be loaded"); }
    if (acpResult.status === "fulfilled") { acpState = { loading: false, error: "", loaded: true }; acpResult.value.forEach((session) => next.set(session.key, session)); } else { acpState = { loading: false, error: errorMessage(acpResult.reason, "Managed ACP sessions could not be loaded"), loaded: false }; nextErrors.push("Managed ACP sessions could not be loaded"); }
    setSessions([...next.values()]); setErrors(nextErrors); setProviderStates({ codex: codexState, acp: acpState }); setLoading(false);
  }, [authorized]);
  useEffect(() => { void refresh(); const timer = window.setInterval(() => void refresh(), 10000); return () => { window.clearInterval(timer); requestRef.current?.abort(); }; }, [refresh]);
  return { sessions, loading, errors, providerStates, refresh };
}
