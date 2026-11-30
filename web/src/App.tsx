import { FormEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  Archive,
  Check,
  ChevronLeft,
  CircleAlert,
  CircleDot,
  Clipboard,
  Code2,
  Compass,
  Copy,
  Database,
  Folder,
  History,
  House,
  LoaderCircle,
  Menu,
  Moon,
  PanelLeft,
  Plus,
  RefreshCw,
  Send,
  Settings2,
  ShieldCheck,
  Sparkles,
  Sun,
  TerminalSquare,
  Trash2,
  Wifi,
  WifiOff,
  X,
  Zap,
} from "lucide-react";

type Json = Record<string, any>;
type StatusKind = "idle" | "running" | "approval" | "error" | "disconnected" | "unknown";
type SessionRow = { loadedOnDaemon: boolean; thread: Json };
type MessageData = { id: string; role: "user" | "assistant" | "tool"; text: string; label?: string };

const api = async <T,>(path: string, init?: RequestInit): Promise<T> => {
  const response = await fetch(`/api${path}`, { credentials: "include", ...init, headers: { "Content-Type": "application/json", ...(init?.headers || {}) } });
  const payload = await response.json().catch(() => ({}));
  if (!response.ok) throw new Error(payload.error || `Request failed (${response.status})`);
  return payload as T;
};

function shortId(id: string) {
  return id.length > 12 ? `${id.slice(0, 6)}…${id.slice(-5)}` : id;
}

function workspaceName(cwd: string) {
  if (cwd === "(unknown workspace)") return cwd;
  return cwd.split("/").filter(Boolean).at(-1) || cwd;
}

function latestActivity(thread: Json) {
  const raw = thread.updatedAt || thread.lastUpdatedAt || thread.createdAt;
  if (!raw) return "Recent";
  const date = new Date(raw);
  if (Number.isNaN(date.getTime())) return "Recent";
  return new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" }).format(date);
}

function statusFor(thread: Json, live?: StatusKind): StatusKind {
  if (live) return live;
  const type = thread?.status?.type || thread?.status || "unknown";
  if (typeof type !== "string") return "unknown";
  if (["active", "running", "inProgress"].includes(type)) return "running";
  if (["idle", "notLoaded"].includes(type)) return "idle";
  if (["systemError", "error", "failed"].includes(type)) return "error";
  return "unknown";
}

function statusLabel(status: StatusKind) {
  return { idle: "Idle", running: "Working", approval: "Approval", error: "Error", disconnected: "Offline", unknown: "Unknown" }[status];
}

function contentText(value: any): string {
  if (typeof value === "string") return value;
  if (Array.isArray(value)) return value.map(contentText).filter(Boolean).join("\n");
  if (value && typeof value === "object") return contentText(value.text ?? value.content ?? value.message ?? value.output ?? value.value ?? "");
  return "";
}

function historyMessages(history: any[]): MessageData[] {
  const messages: MessageData[] = [];
  history.forEach((entry, entryIndex) => {
    const turn = entry?.turn || entry;
    const items = Array.isArray(turn?.items) ? turn.items : [];
    items.forEach((item: any, itemIndex: number) => {
      const type = String(item?.type || item?.kind || "").toLowerCase();
      const text = contentText(item?.text ?? item?.content ?? item?.message ?? item?.output ?? item?.command);
      if (!text && !type.includes("execution") && !type.includes("change")) return;
      const role = type.includes("user") || type.includes("input") ? "user" : type.includes("execution") || type.includes("change") || type.includes("tool") ? "tool" : "assistant";
      messages.push({ id: `${entryIndex}-${itemIndex}`, role, text: text || type, label: role === "tool" ? item?.title || item?.type || "Activity" : undefined });
    });
    if (!items.length) {
      const text = contentText(turn?.input ?? turn?.output ?? turn?.message ?? turn?.text);
      if (text) messages.push({ id: `${entryIndex}`, role: "assistant", text });
    }
  });
  return messages;
}

function eventText(event: Json) {
  return contentText(event?.params?.delta ?? event?.params?.text ?? event?.params?.message ?? event?.params?.item);
}

function useSessions(authorized: boolean) {
  const [groups, setGroups] = useState<Record<string, SessionRow[]>>({});
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const refresh = useCallback(async () => {
    if (!authorized) return;
    setLoading(true);
    try {
      const data = await api<{ workspaces: Record<string, SessionRow[]> }>("/sessions");
      setGroups(data.workspaces || {});
      setError("");
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : "Could not refresh sessions");
    } finally {
      setLoading(false);
    }
  }, [authorized]);
  useEffect(() => { refresh(); const timer = window.setInterval(refresh, 10000); return () => window.clearInterval(timer); }, [refresh]);
  const rows = useMemo(() => Object.entries(groups).flatMap(([cwd, sessions]) => sessions.map((row) => ({ cwd, ...row }))), [groups]);
  return { groups, rows, loading, error, refresh };
}

function App() {
  const [paired, setPaired] = useState<boolean | null>(null);
  const [pairError, setPairError] = useState("");
  const [theme, setTheme] = useState<"dark" | "light">("dark");
  const [selectedId, setSelectedId] = useState("");
  const [mobileSidebar, setMobileSidebar] = useState(false);
  const [newSessionOpen, setNewSessionOpen] = useState(false);
  const [toast, setToast] = useState("");
  const authorized = paired === true;
  const sessionData = useSessions(authorized);
  const selected = sessionData.rows.find((row) => row.thread.id === selectedId);

  useEffect(() => {
    api<{ paired: boolean }>("/auth/state").then((data) => setPaired(data.paired)).catch(() => setPaired(false));
  }, []);
  useEffect(() => { document.documentElement.dataset.theme = theme; }, [theme]);
  useEffect(() => { if (!selected && sessionData.rows[0]) setSelectedId(sessionData.rows[0].thread.id); }, [selected, sessionData.rows]);
  useEffect(() => { if (toast) { const timer = window.setTimeout(() => setToast(""), 2800); return () => window.clearTimeout(timer); } }, [toast]);

  const pair = async (code: string) => {
    try { await api("/auth/pair", { method: "POST", body: JSON.stringify({ code }) }); setPaired(true); setPairError(""); }
    catch (caught) { setPairError(caught instanceof Error ? caught.message : "Pairing failed"); }
  };

  if (paired === null) return <Splash />;
  if (!paired) return <PairScreen error={pairError} onPair={pair} />;
  const revoke = async () => {
    if (!window.confirm("Revoke this device pairing? You will need the new local pairing code to connect again.")) return;
    try { await api("/auth/revoke", { method: "POST" }); setPaired(false); setToast("Device revoked. Pair again from the service code."); }
    catch (caught) { setToast(caught instanceof Error ? caught.message : "Could not revoke device"); }
  };
  return <div className="app-shell">
    <Sidebar rows={sessionData.rows} groups={sessionData.groups} selectedId={selectedId} onSelect={(id) => { setSelectedId(id); setMobileSidebar(false); }} onNew={() => setNewSessionOpen(true)} open={mobileSidebar} onClose={() => setMobileSidebar(false)} />
    <main className="main-panel">
      <Header selected={selected?.thread} loading={sessionData.loading} onRefresh={sessionData.refresh} onMenu={() => setMobileSidebar(true)} theme={theme} onTheme={() => setTheme(theme === "dark" ? "light" : "dark")} onRevoke={revoke} />
      {sessionData.error && <div className="error-banner"><CircleAlert size={16} /> {sessionData.error} <button onClick={sessionData.refresh}>Retry</button></div>}
      {selected ? <Chat session={selected} onToast={setToast} onRefresh={sessionData.refresh} /> : <EmptySessions onNew={() => setNewSessionOpen(true)} />}
    </main>
    {newSessionOpen && <NewSession onClose={() => setNewSessionOpen(false)} onCreated={(id) => { setNewSessionOpen(false); setSelectedId(id); sessionData.refresh(); }} />}
    {toast && <div className="toast" role="status"><Check size={16} /> {toast}</div>}
  </div>;
}

function Splash() { return <div className="splash"><div className="brand-mark"><Sparkles size={22} /></div><span>Waking up Pilot…</span></div>; }

function PairScreen({ error, onPair }: { error: string; onPair: (code: string) => void }) {
  const [code, setCode] = useState("");
  const submit = (event: FormEvent) => { event.preventDefault(); onPair(code); };
  return <div className="pair-screen"><div className="pair-card">
    <div className="brand-mark large"><Sparkles size={28} /></div><p className="eyebrow">PRIVATE DEVICE PAIRING</p><h1>Welcome to Pilot.</h1>
    <p className="muted">Enter the one-time pairing code printed by the CodexPilot service on your workstation.</p>
    <form onSubmit={submit}><label htmlFor="pair-code">Pairing code</label><input id="pair-code" value={code} onChange={(event) => setCode(event.target.value)} placeholder="paste code" autoComplete="one-time-code" autoFocus /><button className="primary-button" type="submit" disabled={!code.trim()}>Pair this device <ChevronLeft size={17} className="rotate-180" /></button></form>
    {error && <p className="form-error"><CircleAlert size={15} /> {error}</p>}
    <div className="trust-note"><ShieldCheck size={17} /><span>Local access only. Conversations never enter the service worker cache.</span></div>
  </div></div>;
}

function Sidebar({ rows, groups, selectedId, onSelect, onNew, open, onClose }: { rows: Array<{ cwd: string; loadedOnDaemon: boolean; thread: Json }>; groups: Record<string, SessionRow[]>; selectedId: string; onSelect: (id: string) => void; onNew: () => void; open: boolean; onClose: () => void }) {
  return <aside className={`sidebar ${open ? "is-open" : ""}`}><div className="sidebar-head"><div className="wordmark"><div className="brand-mark"><Sparkles size={17} /></div><span>CodexPilot</span></div><button className="icon-button close-mobile" onClick={onClose} aria-label="Close navigation"><X size={18} /></button></div>
    <div className="sidebar-caption"><span>YOUR WORKSPACES</span><span>{rows.length}</span></div>
    <div className="session-list">{Object.entries(groups).map(([cwd, entries]) => <div className="workspace" key={cwd}><div className="workspace-name"><Folder size={14} /><span title={cwd}>{workspaceName(cwd)}</span><small>{entries.length}</small></div>{entries.map((entry) => <button key={entry.thread.id} className={`session-card ${selectedId === entry.thread.id ? "selected" : ""}`} onClick={() => onSelect(entry.thread.id)}><div className="session-card-title"><span>{entry.thread.name || entry.thread.title || `Session ${shortId(entry.thread.id)}`}</span><StatusDot status={statusFor(entry.thread)} /></div><div className="session-card-meta"><span>{entry.loadedOnDaemon ? "Live" : "History"}</span><span>{latestActivity(entry.thread)}</span></div></button>)}</div>)}{!rows.length && <div className="sidebar-empty"><Database size={22} /><span>No sessions yet</span><small>Start one from a directory to see it here.</small></div>}</div>
    <button className="new-session-button" onClick={onNew}><Plus size={17} /> New session</button><div className="sidebar-foot"><span><ShieldCheck size={14} /> Protected local access</span><span>Codex 0.172</span></div>
  </aside>;
}

function Header({ selected, loading, onRefresh, onMenu, theme, onTheme, onRevoke }: { selected?: Json; loading: boolean; onRefresh: () => void; onMenu: () => void; theme: "dark" | "light"; onTheme: () => void; onRevoke: () => void }) {
  return <header className="topbar"><button className="icon-button menu-button" onClick={onMenu} aria-label="Open navigation"><Menu size={20} /></button><div className="mobile-title"><span>{selected ? selected.name || selected.title || "Current session" : "CodexPilot"}</span><small>{selected?.cwd || "Choose a workspace"}</small></div><div className="top-actions"><span className="connection"><span className="live-dot" /> Connected</span><button className="icon-button" onClick={onRefresh} disabled={loading} aria-label="Refresh sessions"><RefreshCw size={17} className={loading ? "spin" : ""} /></button><button className="icon-button" onClick={onTheme} aria-label="Toggle theme">{theme === "dark" ? <Sun size={17} /> : <Moon size={17} />}</button><button className="avatar-button" onClick={onRevoke} aria-label="Revoke this device" title="Revoke this device"><Settings2 size={16} /></button></div></header>;
}

function StatusDot({ status }: { status: StatusKind }) { return <span className={`status-dot ${status}`} title={statusLabel(status)} />; }

function SessionFacts({ thread }: { thread: Json }) {
  const model = thread.model || thread.modelName || thread.modelProvider;
  const reasoning = thread.reasoningEffort || thread.reasoning?.effort;
  const usage = thread.tokenUsage || thread.usage;
  const tokens = usage && (usage.totalTokens ?? usage.total ?? (usage.inputTokens || usage.outputTokens));
  const facts = [model && `Model ${model}`, reasoning && `Reasoning ${reasoning}`, tokens && `${tokens.toLocaleString?.() || tokens} tokens`].filter(Boolean);
  return facts.length ? <div className="session-facts">{facts.map((fact) => <span key={String(fact)}>{fact}</span>)}</div> : null;
}

function EmptySessions({ onNew }: { onNew: () => void }) { return <section className="empty-state"><div className="empty-orbit"><Compass size={33} /></div><p className="eyebrow">A QUIET PLACE TO START</p><h1>No session selected</h1><p className="muted">Choose a conversation from the left, or start a fresh session in a disposable workspace.</p><button className="primary-button" onClick={onNew}><Plus size={17} /> New session</button></section>; }

function Chat({ session, onToast, onRefresh }: { session: { cwd: string; loadedOnDaemon: boolean; thread: Json }; onToast: (message: string) => void; onRefresh: () => void }) {
  const [history, setHistory] = useState<any[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [live, setLive] = useState<StatusKind>();
  const [activeTurn, setActiveTurn] = useState("");
  const [stream, setStream] = useState("");
  const [activities, setActivities] = useState<Json[]>([]);
  const [composer, setComposer] = useState("");
  const [sending, setSending] = useState(false);
  const endRef = useRef<HTMLDivElement>(null);
  const thread = session.thread;
  const threadId = String(thread.id);
  const messages = useMemo(() => historyMessages(history), [history]);
  const state = statusFor(thread, live);

  const load = useCallback(async () => {
    setLoading(true);
    try { const data = await api<any[]>(`/sessions/${encodeURIComponent(threadId)}/history`); setHistory(data); setError(""); }
    catch (caught) { setError(caught instanceof Error ? caught.message : "History unavailable"); }
    finally { setLoading(false); }
  }, [threadId]);
  useEffect(() => { setLive(undefined); setActiveTurn(""); setStream(""); setActivities([]); load(); }, [load]);
  useEffect(() => {
    const socket = new WebSocket(`${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/api/events/${encodeURIComponent(threadId)}`);
    socket.onmessage = (message) => {
      const event = JSON.parse(message.data) as Json;
      const method = String(event.method || "");
      if (method === "pilot/disconnected") { setLive("disconnected"); return; }
      if (method === "pilot/event-gap") { setActivities((items) => [...items.slice(-4), event]); load(); return; }
      if (method.includes("approval") || method.includes("requestApproval")) { setLive("approval"); setActivities((items) => [...items.slice(-4), event]); return; }
      if (method === "turn/started") { const id = event.params?.turn?.id || event.params?.turnId; if (id) setActiveTurn(id); setLive("running"); return; }
      if (method === "turn/completed") { setLive("idle"); setActiveTurn(""); setStream(""); load(); return; }
      if (method.includes("status") || method === "thread/status/changed") { const type = event.params?.status?.type || event.params?.thread?.status?.type; if (type === "idle") setLive("idle"); else if (type === "active" || type === "running") setLive("running"); else if (type === "systemError") setLive("error"); return; }
      const text = eventText(event);
      if (text && (method.includes("delta") || method.includes("message"))) { setStream((value) => value + text); setLive("running"); }
      if (method.includes("execution") || method.includes("file") || method.includes("tool")) setActivities((items) => [...items.slice(-4), event]);
    };
    socket.onerror = () => setLive("disconnected");
    return () => socket.close();
  }, [threadId, load]);
  useEffect(() => { endRef.current?.scrollIntoView({ behavior: "smooth" }); }, [messages.length, stream, activities.length]);

  const submit = async (event: FormEvent) => {
    event.preventDefault(); const text = composer.trim(); if (!text || sending) return;
    setSending(true); setError("");
    try {
      if (state === "running" || state === "approval") { if (!activeTurn) throw new Error("No exact active turn is available yet"); await api(`/sessions/${encodeURIComponent(threadId)}/turns/${encodeURIComponent(activeTurn)}/steer`, { method: "POST", body: JSON.stringify({ text }) }); }
      else { const result = await api<Json>(`/sessions/${encodeURIComponent(threadId)}/turns`, { method: "POST", body: JSON.stringify({ text }) }); setActiveTurn(result.turn?.id || ""); setLive("running"); }
      setComposer("");
    } catch (caught) { setError(caught instanceof Error ? caught.message : "Task was refused"); }
    finally { setSending(false); }
  };
  const stop = async () => { if (!activeTurn) return; setSending(true); try { await api(`/sessions/${encodeURIComponent(threadId)}/turns/${encodeURIComponent(activeTurn)}/interrupt`, { method: "POST" }); onToast("Interrupt requested for this turn."); } catch (caught) { setError(caught instanceof Error ? caught.message : "Interrupt was refused"); } finally { setSending(false); } };

  return <section className="chat-view"><div className="chat-heading"><div><div className="crumb"><House size={13} /> {workspaceName(session.cwd)} <span>/</span> {session.loadedOnDaemon ? "Live session" : "Stored history"}</div><h1>{thread.name || thread.title || "A Codex conversation"}</h1><p title={session.cwd}>{session.cwd}</p><SessionFacts thread={thread} /></div><div className="heading-status"><StatusDot status={state} /><span>{statusLabel(state)}</span>{!session.loadedOnDaemon && <span className="history-chip"><History size={13} /> Read-only history</span>}</div></div>
    {error && <div className="error-banner"><CircleAlert size={16} /> {error}<button onClick={load}>Retry</button></div>}
    <div className="message-scroll">{loading ? <div className="loading-card"><LoaderCircle className="spin" size={20} /> Loading conversation…</div> : messages.length ? messages.map((message) => <MessageBubble key={message.id} message={message} onToast={onToast} />) : <div className="conversation-empty"><div className="empty-orbit small"><Sparkles size={21} /></div><h2>A fresh page</h2><p className="muted">Send a task when you’re ready. Native approvals stay with your Codex TUI.</p></div>}{stream && <MessageBubble message={{ id: "live", role: "assistant", text: stream }} live onToast={onToast} />}{activities.length > 0 && <div className="activity-stack">{activities.map((item, index) => <Activity key={`${item.method}-${index}`} event={item} />)}</div>}<div ref={endRef} /></div>
    {!session.loadedOnDaemon ? <div className="locked-composer"><Archive size={17} /><span>This stored session is available as read-only history. Unloaded-session resume is intentionally disabled.</span></div> : <form className="composer-wrap" onSubmit={submit}><div className="composer"><textarea value={composer} onChange={(event) => setComposer(event.target.value)} placeholder={state === "running" ? "Steer the active turn…" : "Ask Codex anything…"} rows={1} onKeyDown={(event) => { if (event.key === "Enter" && !event.shiftKey) { event.preventDefault(); submit(event); } }} /><div className="composer-foot"><span><Zap size={14} /> Exact-turn actions only</span><div>{state === "running" || state === "approval" ? <button type="button" className="stop-button" onClick={stop} disabled={!activeTurn || sending}><SquareIcon /> Interrupt</button> : <span className="composer-hint">Enter to send · Shift + Enter for a new line</span>}<button className="send-button" type="submit" disabled={!composer.trim() || sending || state === "approval"}>{sending ? <LoaderCircle className="spin" size={17} /> : <Send size={17} />}</button></div></div></div></form>}
    <div className="chat-footnote"><span><ShieldCheck size={14} /> Native Codex approvals remain fail-closed</span><button onClick={onRefresh}><RefreshCw size={13} /> Refresh sessions</button></div>
  </section>;
}

function MessageBubble({ message, live, onToast }: { message: MessageData; live?: boolean; onToast: (message: string) => void }) {
  const copy = async () => { await navigator.clipboard?.writeText(message.text); onToast("Copied to clipboard"); };
  return <article className={`message-row ${message.role}`}><div className="message-avatar">{message.role === "user" ? <span>Y</span> : message.role === "tool" ? <TerminalSquare size={16} /> : <Sparkles size={16} />}</div><div className="message-content">{message.label && <div className="activity-label"><Code2 size={13} /> {message.label}</div>}<div className="message-bubble"><ReactMarkdown remarkPlugins={[remarkGfm]} components={{ code({ className, children, ...props }) { const inline = !className; return inline ? <code className="inline-code" {...props}>{children}</code> : <pre className="code-block"><code className={className} {...props}>{children}</code><button className="copy-code" onClick={() => { void navigator.clipboard?.writeText(String(children).replace(/\n$/, "")); onToast("Code copied"); }} aria-label="Copy code"><Copy size={14} /></button></pre>; } }}>{message.text}</ReactMarkdown>{live && <span className="typing-caret" />}</div><button className="copy-message" onClick={() => void copy()} aria-label="Copy message"><Clipboard size={13} /></button></div></article>;
}

function Activity({ event }: { event: Json }) { return <div className="activity-card"><div className="activity-icon"><TerminalSquare size={15} /></div><div><strong>{event.method === "pilot/event-gap" ? "A few live events were missed" : "Tool activity"}</strong><p>{event.params?.message || event.params?.status?.type || "Native Codex activity is available in the session."}</p></div></div>; }
function SquareIcon() { return <span className="square-icon" />; }

function NewSession({ onClose, onCreated }: { onClose: () => void; onCreated: (id: string) => void }) {
  const [cwd, setCwd] = useState(""); const [error, setError] = useState(""); const [busy, setBusy] = useState(false);
  const submit = async (event: FormEvent) => { event.preventDefault(); setBusy(true); try { const data = await api<Json>("/sessions", { method: "POST", body: JSON.stringify({ cwd: cwd.trim() || null }) }); if (data.id) onCreated(data.id); else throw new Error("The daemon returned no session id"); } catch (caught) { setError(caught instanceof Error ? caught.message : "Could not create session"); } finally { setBusy(false); } };
  return <div className="modal-backdrop" role="presentation" onMouseDown={(event) => { if (event.currentTarget === event.target) onClose(); }}><div className="modal-card" role="dialog" aria-modal="true" aria-labelledby="new-session-title"><button className="modal-close icon-button" onClick={onClose} aria-label="Close"><X size={18} /></button><div className="brand-mark"><Plus size={18} /></div><p className="eyebrow">NEW CONVERSATION</p><h2 id="new-session-title">Choose a workspace</h2><p className="muted">This starts a new native Codex session. Existing sessions are never resumed automatically.</p><form onSubmit={submit}><label htmlFor="cwd">Absolute directory path</label><input id="cwd" value={cwd} onChange={(event) => setCwd(event.target.value)} placeholder="/home/you/project" autoFocus /><div className="modal-actions"><button type="button" className="secondary-button" onClick={onClose}>Cancel</button><button type="submit" className="primary-button" disabled={busy}>{busy ? <LoaderCircle className="spin" size={16} /> : <Plus size={16} />} Create session</button></div></form>{error && <p className="form-error"><CircleAlert size={15} /> {error}</p>}</div></div>;
}

export default App;
