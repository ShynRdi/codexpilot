import { useEffect, useState } from "react";

type Json = Record<string, any>;

export function AgentPicker({ value, onChange }: { value: string; onChange: (instanceId: string) => void }) {
  const [agents, setAgents] = useState<Json[]>([]);
  useEffect(() => { void fetch("/api/v2/agents", { credentials: "include" }).then((response) => response.json()).then((data) => setAgents(Array.isArray(data.runtime?.providers) ? data.runtime.providers : [])).catch(() => setAgents([])); }, []);
  return <label className="session-picker"><span className="sr-only">Agent instance</span><select aria-label="Agent instance" value={value} onChange={(event) => onChange(event.target.value)}><option value="">Choose an agent</option>{agents.map((agent) => <option key={String(agent.instance?.instanceId || agent.provider?.providerId)} value={String(agent.instance?.instanceId || "")}>{String(agent.provider?.displayName || agent.provider?.providerId)} · {String(agent.instance?.instanceId || "unavailable")}</option>)}</select></label>;
}

