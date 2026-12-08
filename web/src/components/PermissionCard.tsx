type Json = Record<string, any>;

export function PermissionCard({ permission, onDecision, busy = false }: { permission: Json; onDecision: (optionId?: string, cancel?: boolean) => void; busy?: boolean }) {
  const options = Array.isArray(permission.options) ? permission.options as Json[] : [];
  return <article className="approval-card" aria-label="Agent permission request"><div className="approval-head"><div><strong>Approval requested</strong><small>{String(permission.toolCall?.title || permission.toolCall?.name || "Agent action")}</small></div><small>Expires {new Date(Number(permission.expiresAt || 0) * 1000).toLocaleTimeString()}</small></div><div className="approval-actions">{options.map((option) => <button key={String(option.optionId)} className="secondary-button" disabled={busy} onClick={() => onDecision(String(option.optionId))}>{String(option.name || option.label || option.optionId)}</button>)}<button className="secondary-button" disabled={busy} onClick={() => onDecision(undefined, true)}>Cancel</button></div></article>;
}

