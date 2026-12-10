import { useEffect, useState } from "react";
import { notifyAuthenticationLoss } from "../lib/apiError";

type Provider = {
  provider?: {
    displayName?: string;
    providerId?: string;
    availabilityStatus?: string;
    evidence?: string;
    authentication?: string;
    limitation?: string;
  };
  instance?: { instanceId?: string };
  workspaceRoots?: string[];
};

type AgentResponse = { runtime?: { providers?: Provider[] } };

export function AgentPicker({ value, onChange }: { value: string; onChange: (instanceId: string) => void }) {
  const [agents, setAgents] = useState<Provider[]>([]);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    const controller = new AbortController();
    void fetch("/api/v2/agents", { credentials: "include", signal: controller.signal })
      .then(async (response) => {
        const data = await response.json().catch(() => ({})) as AgentResponse;
        if (!response.ok) { notifyAuthenticationLoss(response.status); throw new Error(response.status === 401 ? "Authentication required" : "Agent catalog is unavailable"); }
        setAgents(Array.isArray(data.runtime?.providers) ? data.runtime.providers : []);
        setError("");
      })
      .catch((caught: unknown) => {
        if (caught instanceof DOMException && caught.name === "AbortError") return;
        setAgents([]);
        setError(caught instanceof Error ? caught.message : "Agent catalog is unavailable");
      })
      .finally(() => setLoading(false));
    return () => controller.abort();
  }, []);

  return <div className="agent-picker-field">
    <label className="session-picker" htmlFor="agent-instance-select">
      <span className="sr-only">Agent instance</span>
      <select id="agent-instance-select" aria-label="Agent instance" value={value} onChange={(event) => onChange(event.target.value)} disabled={loading || Boolean(error)}>
        <option value="">{loading ? "Loading agents…" : error ? "Agents unavailable" : "Choose an agent"}</option>
        {agents.map((agent) => {
          const instanceId = String(agent.instance?.instanceId || "");
          const name = String(agent.provider?.displayName || agent.provider?.providerId || "Agent");
          const state = String(agent.provider?.availabilityStatus || "configured");
          return <option key={instanceId} value={instanceId}>{name} · {instanceId} · {state}</option>;
        })}
      </select>
    </label>
    {error && <small className="field-error" role="alert">{error}</small>}
    {!loading && !error && !agents.length && <small className="field-help">No configured ACP instance is available. Configure one locally before creating a managed session.</small>}
  </div>;
}

