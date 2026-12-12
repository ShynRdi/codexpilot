import { AlertTriangle, Check, Clock3, LoaderCircle, X } from "lucide-react";
import { PendingPermission } from "../lib/sessionTypes";

type Props = {
  permission: PendingPermission;
  onDecision: (optionId?: string, cancel?: boolean) => Promise<void> | void;
};

export function PermissionCard({ permission, onDecision }: Props) {
  const expired = typeof permission.expiresAt === "number" && permission.expiresAt > 0 && permission.expiresAt * 1000 <= Date.now() && permission.state === "pending";
  const closed = expired || permission.state === "resolved" || permission.state === "expired";
  const busy = permission.state === "submitting";
  const status = expired ? "expired" : permission.state;
  const expires = permission.expiresAt ? new Date(permission.expiresAt * 1000).toLocaleTimeString() : "when the agent decides";
  const action = permission.action || String(permission.toolCall?.title || permission.toolCall?.name || "Agent action");
  const choose = (optionId?: string, cancel = false) => { if (!closed && !busy) void Promise.resolve(onDecision(optionId, cancel)).catch(() => undefined); };
  return <article className="approval-card" aria-label="Agent permission request" data-permission-id={permission.id}>
    <div className="approval-head"><div className="approval-icon"><Clock3 size={16} /></div><div><strong>{status === "pending" || status === "submitting" ? "Approval requested" : status === "failed" ? "Approval failed" : status === "unknown" ? "Approval outcome unknown" : "Approval resolved"}</strong><small>{action}</small></div><span className="approval-badge">{permission.agent || "Agent"}</span></div>
    <div className="approval-details"><p>{permission.toolCall?.description ? String(permission.toolCall.description) : "Choose one of the options offered by the agent."}</p><small>Expires {expires}</small></div>
    {permission.error && <p className="permission-error" role="alert"><AlertTriangle size={14} /> {permission.error}</p>}
    {closed || status === "failed" || status === "unknown" ? <p className="approval-closed" role="status">{status === "unknown" ? <AlertTriangle size={14} /> : <Check size={14} />} {status === "unknown" ? "The result could not be reconciled. Do not retry automatically." : status === "expired" ? "This request expired." : status === "failed" ? "The decision was not accepted." : "Decision recorded."}</p> : <div className="approval-actions">{permission.options.map((option) => <button key={option.optionId} className="secondary-button" type="button" disabled={busy} onClick={() => choose(option.optionId)} title={option.description}>{busy ? <LoaderCircle className="spin" size={14} /> : option.label}</button>)}<button className="secondary-button" type="button" disabled={busy} onClick={() => choose(undefined, true)}><X size={14} /> Cancel</button></div>}
  </article>;
}
