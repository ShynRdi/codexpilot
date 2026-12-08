import { useCallback, useEffect, useState } from "react";
import { sessionKey, SessionRef } from "../lib/sessionTypes";

type Json = Record<string, any>;

export function useUnifiedSessions(authorized: boolean) {
  const [sessions, setSessions] = useState<SessionRef[]>([]);
  const [loading, setLoading] = useState(false);
  const [errors, setErrors] = useState<string[]>([]);
  const refresh = useCallback(async () => {
    if (!authorized) return;
    setLoading(true);
    const [codex, acp] = await Promise.allSettled([
      fetch("/api/sessions", { credentials: "include" }).then((response) => response.json()),
      fetch("/api/v2/sessions?limit=100", { credentials: "include" }).then((response) => response.json()),
    ]);
    const next: SessionRef[] = [];
    const nextErrors: string[] = [];
    if (codex.status === "fulfilled") {
      for (const [workspace, rows] of Object.entries(codex.value.workspaces || {})) for (const row of rows as Json[]) {
        const native = String(row.thread?.id || "");
        if (native) next.push({ key: sessionKey("codex", "codex", "local-daemon", native), source: "codex", providerId: "codex", instanceId: "local-daemon", nativeSessionId: native, workspace, title: row.thread?.name });
      }
    } else nextErrors.push("Native Codex sessions could not be loaded");
    if (acp.status === "fulfilled") for (const row of (acp.value.items || []) as Json[]) {
      next.push({ key: sessionKey("acp", String(row.providerId || ""), String(row.instanceId || ""), String(row.nativeSessionId || "")), source: "acp", providerId: String(row.providerId || ""), instanceId: String(row.instanceId || ""), nativeSessionId: String(row.nativeSessionId || ""), internalSessionId: String(row.id), workspace: String(row.workspace || ""), title: row.title, state: row.state });
    }
    else nextErrors.push("Managed ACP sessions could not be loaded");
    setSessions(next); setErrors(nextErrors); setLoading(false);
  }, [authorized]);
  useEffect(() => { void refresh(); const timer = window.setInterval(() => void refresh(), 10000); return () => window.clearInterval(timer); }, [refresh]);
  return { sessions, loading, errors, refresh };
}

