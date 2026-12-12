import { FormEvent, KeyboardEvent, ReactNode, useEffect, useMemo, useRef, useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { AlertCircle, ArrowDown, ArrowLeft, Check, ChevronDown, Copy, LoaderCircle, Send, Square, Wifi, WifiOff } from "lucide-react";
import { useSessionConversation } from "../hooks/useSessionConversation";
import { ConversationMessage, PendingPermission, SessionRef, ToolActivity } from "../lib/sessionTypes";
import { PermissionCard } from "./PermissionCard";

function CodeBlock({ children, className }: { children?: ReactNode; className?: string }) {
  const [copied, setCopied] = useState(false);
  const text = String(children ?? "").replace(/\n$/, "");
  const copy = () => { void navigator.clipboard?.writeText(text).then(() => { setCopied(true); window.setTimeout(() => setCopied(false), 1200); }).catch(() => undefined); };
  return <pre className="code-block"><button className="copy-code" type="button" aria-label="Copy code" onClick={copy}>{copied ? <Check size={14} /> : <Copy size={14} />}</button><code className={className}>{text}</code></pre>;
}

export function MarkdownContent({ text }: { text: string }) {
  return <ReactMarkdown remarkPlugins={[remarkGfm]} skipHtml components={{ code({ children, className }) { return <CodeBlock className={className}>{children}</CodeBlock>; }, a({ href, children }) { return <a href={href} target="_blank" rel="noreferrer">{children}</a>; } }}>{text}</ReactMarkdown>;
}

export function MessageBubble({ message }: { message: ConversationMessage }) {
  return <article className={`message-row ${message.role}`} data-message-id={message.id}><div className="message-content"><div className="message-bubble">{message.role === "user" ? <p>{message.text}</p> : <MarkdownContent text={message.text} />}</div>{message.state === "streaming" && <span className="typing-caret" aria-label="Streaming" />}</div></article>;
}

export function MessageList({ messages }: { messages: ConversationMessage[] }) {
  return <div className="message-list">{messages.length ? messages.map((message) => <MessageBubble key={message.id} message={message} />) : <div className="conversation-empty"><div className="empty-orbit small" /><h2>Start the conversation</h2><p>Your messages and the agent’s replies will appear here in chronological order.</p></div>}</div>;
}

export function ToolCallCard({ tool }: { tool: ToolActivity }) {
  return <details className="activity-event tool-call-card"><summary><span className="activity-event-icon"><LoaderCircle size={14} /></span><span><strong>{tool.title}</strong><small>{tool.state === "completed" ? "Completed" : tool.state === "failed" ? "Failed" : tool.state === "unknown" ? "Outcome unknown" : "In progress"}</small></span><ChevronDown size={14} /></summary>{tool.detail && <div className="activity-event-body">{tool.detail}</div>}</details>;
}

export function ConnectionIndicator({ state }: { state: string }) {
  const connected = state === "connected";
  const label = connected ? "Connected" : state === "reconnecting" ? "Reconnecting" : state === "connecting" ? "Connecting" : state === "unavailable" ? "Unavailable" : "Disconnected";
  return <span className={`connection-indicator ${connected ? "connected" : state}`} role="status">{connected ? <Wifi size={13} /> : <WifiOff size={13} />} {label}</span>;
}

export function ConversationComposer({ draft, setDraft, disabled, activeTurn, onSubmit, onCancel, error }: { draft: string; setDraft: (value: string) => void; disabled: boolean; activeTurn: string; onSubmit: () => void; onCancel: () => void; error: string }) {
  const keyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => { if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) { event.preventDefault(); onSubmit(); } };
  return <form className="composer-wrap" onSubmit={(event: FormEvent) => { event.preventDefault(); onSubmit(); }}><div className="composer"><textarea aria-label="Message agent" value={draft} onChange={(event) => setDraft(event.target.value)} onKeyDown={keyDown} placeholder={activeTurn ? "A turn is running…" : "Message the agent"} rows={2} disabled={disabled && !activeTurn} /><div className="composer-foot"><span className="composer-hint">Enter to send · Shift+Enter for a new line</span><div>{activeTurn && <button className="stop-button" type="button" aria-label={activeTurn === "cancelling" ? "Cancelling turn" : "Stop active turn"} onClick={onCancel} disabled={activeTurn === "cancelling"}><Square size={12} /> {activeTurn === "cancelling" ? "Cancelling…" : "Stop"}</button>}<button className="send-button" type="submit" disabled={!draft.trim() || disabled}>{disabled ? <LoaderCircle className="spin" size={17} /> : <Send size={17} />}</button></div></div></div>{error && <p className="composer-error" role="alert"><AlertCircle size={13} /> {error}</p>}</form>;
}

function draftKey(session: SessionRef) { return `codexpilot-draft-v2:${location.origin}:${session.key}`; }
function negotiatedModel(capabilities: Record<string, unknown>): string {
  if ("currentModelId" in capabilities) return typeof capabilities.currentModelId === "string" ? capabilities.currentModelId : "";
  const negotiated = capabilities.negotiated && typeof capabilities.negotiated === "object" ? capabilities.negotiated as Record<string, unknown> : {};
  const session = negotiated.sessionCapabilities && typeof negotiated.sessionCapabilities === "object" ? negotiated.sessionCapabilities as Record<string, unknown> : {};
  const model = session.model ?? negotiated.model;
  if (typeof model === "string") return model;
  if (model && typeof model === "object") {
    const value = model as Record<string, unknown>;
    return String(value.currentModel ?? value.model ?? value.id ?? "");
  }
  return "";
}

export function UnifiedConversation({ session, onBack }: { session: SessionRef; onBack: () => void }) {
  const conversation = useSessionConversation(session);
  const { messages, permissions, tools, connection, loading, error, notice, activeTurnId, activeTurn, latestTurn, capabilities, sessionState, pagination, submission } = conversation;
  const [draft, setDraft] = useState(() => { try { return localStorage.getItem(draftKey(session)) || ""; } catch { return ""; } });
  const [nearBottom, setNearBottom] = useState(true);
  const scrollRef = useRef<HTMLDivElement>(null);
  const firstRender = useRef(true);
  const historyAnchor = useRef<{ height: number; top: number } | null>(null);
  const previousCount = useRef(0);
  const cancellation = String(capabilities.cancellation ?? "").toLowerCase();
  const canCancel = cancellation !== "false" && cancellation !== "unsupported" && cancellation !== "blocked";
  const model = negotiatedModel(capabilities);
  const resumable = conversation.resumeAvailable;
  const activePermissions = useMemo(() => permissions.filter((permission) => permission.state !== "resolved"), [permissions]);

  useEffect(() => { try { if (draft) localStorage.setItem(draftKey(session), draft); else localStorage.removeItem(draftKey(session)); } catch { /* private browsing can reject storage */ } }, [draft, session]);
  useEffect(() => { const element = scrollRef.current; if (!element) return; if (historyAnchor.current) { const anchor = historyAnchor.current; historyAnchor.current = null; element.scrollTop = element.scrollHeight - anchor.height + anchor.top; } else if (firstRender.current || nearBottom) { element.scrollTop = element.scrollHeight; firstRender.current = false; } previousCount.current = messages.length; }, [messages, nearBottom]);
  const onScroll = () => { const element = scrollRef.current; if (!element) return; const distance = element.scrollHeight - element.scrollTop - element.clientHeight; setNearBottom(distance <= 96); if (element.scrollTop < 80 && pagination.hasOlder && !pagination.loadingOlder) { historyAnchor.current = { height: element.scrollHeight, top: element.scrollTop }; void conversation.loadOlderMessages(); } };
  const submit = async () => { const text = draft.trim(); if (!text || submission !== "idle" || Boolean(activeTurnId)) return; try { await conversation.send(text); setDraft(""); } catch { /* hook exposes the rejection and deliberately preserves the draft */ } };
  const resume = () => { void conversation.resume().catch(() => undefined); };
  return <section className="conversation-screen">
    <header className="conversation-header"><button className="back-button" type="button" onClick={onBack} aria-label="Back to sessions"><ArrowLeft size={18} /><span>Back</span></button><div className="conversation-title"><span>{session.title || session.displayName || session.providerId}</span><small>{session.workspace} · {sessionState || session.state || "stored"}</small></div><div className="conversation-actions"><ConnectionIndicator state={connection} /></div></header>
    <div className="conversation-body"><div className="conversation-context"><div className="context-line"><span>{session.displayName || session.providerId}</span><span className="context-separator">·</span><span>{session.instanceId}</span>{model && <><span className="context-separator">·</span><span>Model: {model}</span></>}</div>{resumable && <button className="secondary-button resume-button" type="button" onClick={resume}>Resume session</button>}</div>
      {(error || notice || latestTurn?.state === "failed") && <div className={`conversation-status ${error || latestTurn?.state === "failed" ? "error" : "notice"}`} role={error || latestTurn?.state === "failed" ? "alert" : "status"}>{error || (latestTurn?.state === "failed" ? "The provider reported a failed turn. Review the error and try again when ready." : notice)}</div>}
      <div className="message-region"><div className="message-scroll" ref={scrollRef} onScroll={onScroll} aria-live="polite">{pagination.loadingOlder && <div className="history-loader">Loading older messages…</div>}{activePermissions.map((permission: PendingPermission) => <PermissionCard key={permission.id} permission={permission} onDecision={(optionId, cancel) => conversation.respondPermission(permission.id, optionId, cancel)} />)}{loading ? <div className="loading-card"><LoaderCircle className="spin" size={19} /> Loading conversation…</div> : <MessageList messages={messages} />}{tools.length > 0 && <div className="activity-stack" aria-label="Tool activity">{tools.map((tool) => <ToolCallCard key={tool.id} tool={tool} />)}</div>}</div>{!nearBottom && <button className="jump-button latest-button" type="button" onClick={() => { const element = scrollRef.current; if (element) element.scrollTo({ top: element.scrollHeight, behavior: "smooth" }); }}><ArrowDown size={14} /> Latest</button>}</div>
      <ConversationComposer draft={draft} setDraft={setDraft} disabled={submission !== "idle" || Boolean(activeTurnId)} activeTurn={canCancel ? (activeTurn?.state === "cancelling" ? "cancelling" : activeTurnId) : ""} onSubmit={() => void submit()} onCancel={() => void conversation.cancel(activeTurnId).catch(() => undefined)} error={error} />
    </div>
  </section>;
}
