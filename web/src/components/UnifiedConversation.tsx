import { FormEvent, useState } from "react";
import { ArrowLeft, LoaderCircle, Send, Square } from "lucide-react";
import { useSessionConversation } from "../hooks/useSessionConversation";
import { SessionRef } from "../lib/sessionTypes";
import { PermissionCard } from "./PermissionCard";

export function UnifiedConversation({ session, onBack }: { session: SessionRef; onBack: () => void }) {
  const { messages, loading, error, activeTurn, send, cancel, controller } = useSessionConversation(session);
  const [draft, setDraft] = useState("");
  const [sending, setSending] = useState(false);
  const [permissions, setPermissions] = useState<Record<string, any>[]>([]);
  const submit = async (event: FormEvent) => { event.preventDefault(); const text = draft.trim(); if (!text || sending) return; setSending(true); try { await send(text); setDraft(""); } finally { setSending(false); } };
  const refreshPermissions = async () => { if (controller) setPermissions(await controller.pendingPermissions()); };
  return <section className="conversation-screen"><div className="conversation-header"><button className="back-button" onClick={onBack}><ArrowLeft size={18} /> <span>Back</span></button><div className="conversation-title"><span>{session.title || session.providerId}</span><small>{session.workspace} · {session.state || "connected"}</small></div></div><div className="conversation-body"><button className="secondary-button" onClick={() => void refreshPermissions()}>Refresh approvals</button>{permissions.map((permission) => <PermissionCard key={String(permission.id)} permission={permission} onDecision={(optionId, cancelDecision) => { if (controller) void controller.respondPermission(String(permission.id), optionId, cancelDecision).then(() => void refreshPermissions()); }} />)}<div className="message-region"><div className="message-scroll">{loading ? <div className="loading-card"><LoaderCircle className="spin" size={19} /> Loading conversation…</div> : messages.map((message) => <article className={`message-bubble ${message.role}`} key={message.id}><div>{message.text}</div></article>)}{error && <p className="error-copy">{error}</p>}</div></div><form className="composer-wrap" onSubmit={submit}><div className="composer"><textarea aria-label="Message agent" value={draft} onChange={(event) => setDraft(event.target.value)} placeholder={activeTurn ? "A turn is running…" : `Message ${session.providerId}`} rows={2} /><button className="send-button" type="submit" disabled={!draft.trim() || sending || Boolean(activeTurn)}>{sending ? <LoaderCircle className="spin" size={17} /> : <Send size={17} />}</button>{activeTurn && <button className="stop-button" type="button" onClick={() => void cancel()}><Square size={12} /> Cancel</button>}</div></form></div></section>;
}

