import { FormEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  Activity as ActivityIcon,
  Archive,
  ArrowLeft,
  ArrowUpRight,
  Bell,
  Check,
  ChevronDown,
  ChevronRight,
  CircleAlert,
  Clipboard,
  Code2,
  Compass,
  Copy,
  Folder,
  History,
  Home,
  LayoutGrid,
  LoaderCircle,
  MessageCircle,
  MoreHorizontal,
  Moon,
  Plus,
  RefreshCw,
  Search,
  Send,
  Settings,
  ShieldCheck,
  Sparkles,
  Square,
  Sun,
  Terminal,
  Wifi,
  WifiOff,
  X,
  Zap,
} from "lucide-react";

type Json = Record<string, any>;
type StatusKind = "idle" | "running" | "approval" | "error" | "disconnected" | "unknown";
type SessionRow = { loadedOnDaemon: boolean; thread: Json };
type SessionView = SessionRow & { cwd: string };
type MessageData = { id: string; role: "user" | "assistant" | "tool"; text: string; label?: string };
type Tab = "home" | "workspaces" | "activity" | "settings" | "conversation";

const api = async <T,>(path: string, init?: RequestInit): Promise<T> => {
  const response = await fetch(`/api${path}`, {
    credentials: "include",
    ...init,
    headers: { "Content-Type": "application/json", ...(init?.headers || {}) },
  });
  const payload = await response.json().catch(() => ({}));
  if (!response.ok) throw new Error(payload.error || `Request failed (${response.status})`);
  return payload as T;
};

function shortId(id: string) { return id.length > 12 ? `${id.slice(0, 6)}…${id.slice(-5)}` : id; }
function workspaceName(cwd: string) { if (cwd === "(unknown workspace)") return "Unknown workspace"; const parts = cwd.split("/").filter(Boolean); return parts[parts.length - 1] || cwd; }
function latestActivity(thread: Json) { const raw = thread.updatedAt || thread.lastUpdatedAt || thread.createdAt; if (!raw) return "Recent"; const date = new Date(raw); return Number.isNaN(date.getTime()) ? "Recent" : new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" }).format(date); }
function statusFor(thread: Json, live?: StatusKind): StatusKind {
  if (live) return live;
  const raw = thread?.status?.type || thread?.status || "unknown";
  if (typeof raw !== "string") return "unknown";
  const type = raw.toLowerCase();
  if (type.includes("approval") || type.includes("waiting")) return "approval";
  if (["active", "running", "inprogress"].includes(type)) return "running";
  if (["idle", "notloaded", "completed"].includes(type)) return "idle";
  if (["systemerror", "error", "failed"].includes(type)) return "error";
  if (type.includes("disconnect")) return "disconnected";
  return "unknown";
}
function statusLabel(status: StatusKind) { return { idle: "Idle", running: "Working", approval: "Needs you", error: "Error", disconnected: "Offline", unknown: "Unknown" }[status]; }
function statusDescription(status: StatusKind) { return { idle: "Ready when you are", running: "Codex is working", approval: "Waiting for approval", error: "Needs a closer look", disconnected: "Connection lost", unknown: "Status unavailable" }[status]; }
function titleFor(thread: Json) { return thread.name || thread.title || (thread.id ? `Session ${shortId(String(thread.id))}` : "Codex conversation"); }
function previewFor(thread: Json) { const preview = thread.preview || thread.lastMessage || thread.summary || thread.subject; if (typeof preview === "string" && preview.trim()) return preview.trim(); return thread.status?.type === "active" ? "Live conversation" : "A quiet conversation waiting for you"; }
function contentText(value: any): string { if (typeof value === "string") return value; if (Array.isArray(value)) return value.map(contentText).filter(Boolean).join("\n"); if (value && typeof value === "object") return contentText(value.text ?? value.content ?? value.message ?? value.output ?? value.value ?? ""); return ""; }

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
    if (!items.length) { const text = contentText(turn?.input ?? turn?.output ?? turn?.message ?? turn?.text); if (text) messages.push({ id: `${entryIndex}`, role: "assistant", text }); }
  });
  return messages;
}
function eventText(event: Json) { return contentText(event?.params?.delta ?? event?.params?.text ?? event?.params?.message ?? event?.params?.item); }
function prettyActivityLabel(value: string) {
  const normalized = value.toLowerCase();
  if (normalized.includes("commandexecution")) return "Command activity";
  if (normalized.includes("filechange") || normalized.includes("file_change")) return "File changes";
  if (normalized.includes("event-gap")) return "Live event recovery";
  return value.replace(/[/:]/g, " · ").replace(/([a-z])([A-Z])/g, "$1 $2");
}

function BrandMark({ large = false }: { large?: boolean }) {
  return <span className={`brand-mark${large ? " brand-mark-large" : ""}`} aria-hidden="true"><svg viewBox="0 0 40 40" fill="none"><path d="M20 5.5c7.95 0 14.5 6.5 14.5 14.5S27.95 34.5 20 34.5 5.5 27.95 5.5 20 12.05 5.5 20 5.5Z" stroke="currentColor" strokeWidth="1.8" opacity=".52"/><path d="m20.2 10.3 3.1 7.1 7.1 3.1-7.1 3.1-3.1 7.1-3.1-7.1-7.1-3.1 7.1-3.1 3.1-7.1Z" fill="currentColor"/><circle cx="29.5" cy="10.5" r="2.2" fill="currentColor"/></svg></span>;
}

function useSessions(authorized: boolean) {
  const [groups, setGroups] = useState<Record<string, SessionRow[]>>({});
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const refresh = useCallback(async () => {
    if (!authorized) return;
    setLoading(true);
    try { const data = await api<{ workspaces: Record<string, SessionRow[]> }>("/sessions"); setGroups(data.workspaces || {}); setError(""); }
    catch (caught) { setError(caught instanceof Error ? caught.message : "Could not refresh sessions"); }
    finally { setLoading(false); }
  }, [authorized]);
  useEffect(() => { void refresh(); const timer = window.setInterval(refresh, 10000); return () => window.clearInterval(timer); }, [refresh]);
  const rows = useMemo(() => Object.entries(groups).flatMap(([cwd, sessions]) => sessions.map((row) => ({ cwd, ...row }))), [groups]);
  return { groups, rows, loading, error, refresh };
}

function App() {
  const [paired, setPaired] = useState<boolean | null>(null);
  const [pairError, setPairError] = useState("");
  const [theme, setTheme] = useState<"dark" | "light">(() => (localStorage.getItem("codexpilot-theme") === "light" ? "light" : "dark"));
  const [tab, setTab] = useState<Tab>("home");
  const [selectedId, setSelectedId] = useState("");
  const [newSessionOpen, setNewSessionOpen] = useState(false);
  const [toast, setToast] = useState("");
  const authorized = paired === true;
  const sessionData = useSessions(authorized);
  const selected = sessionData.rows.find((row) => String(row.thread.id) === selectedId);

  useEffect(() => { api<{ paired: boolean }>("/auth/state").then((data) => setPaired(data.paired)).catch(() => setPaired(false)); }, []);
  useEffect(() => { document.documentElement.dataset.theme = theme; localStorage.setItem("codexpilot-theme", theme); }, [theme]);
  useEffect(() => { if (!selected && sessionData.rows[0]) setSelectedId(String(sessionData.rows[0].thread.id)); }, [selected, sessionData.rows]);
  useEffect(() => { if (!toast) return; const timer = window.setTimeout(() => setToast(""), 3000); return () => window.clearTimeout(timer); }, [toast]);
  useEffect(() => { if (tab === "conversation") window.scrollTo({ top: 0, behavior: "auto" }); }, [tab, selectedId]);

  const openSession = (id: string) => { setSelectedId(id); setTab("conversation"); };
  const pair = async (code: string) => { try { await api("/auth/pair", { method: "POST", body: JSON.stringify({ code }) }); setPaired(true); setPairError(""); } catch (caught) { setPairError(caught instanceof Error ? caught.message : "Pairing failed"); } };
  const revoke = async () => { if (!window.confirm("Revoke this device pairing? You will need a new local pairing code to connect again.")) return; try { await api("/auth/revoke", { method: "POST" }); setPaired(false); setToast("Device revoked. Pair again from the service code."); } catch (caught) { setToast(caught instanceof Error ? caught.message : "Could not revoke device"); } };

  if (paired === null) return <Splash />;
  if (!paired) return <PairScreen error={pairError} onPair={pair} />;
  const activeTab = tab === "conversation" && selected ? "conversation" : tab;
  return <div className="app-shell"><DesktopNav active={activeTab} rows={sessionData.rows} selectedId={selectedId} onSelect={openSession} onNavigate={setTab} onNew={() => setNewSessionOpen(true)} /><main className={`main-panel ${activeTab === "conversation" ? "is-conversation" : ""}`}><AppHeader tab={activeTab} selected={selected?.thread} loading={sessionData.loading} error={sessionData.error} onRefresh={sessionData.refresh} onTheme={() => setTheme(theme === "dark" ? "light" : "dark")} theme={theme} />{sessionData.error && <ErrorBanner message={sessionData.error} onRetry={sessionData.refresh} />}{activeTab === "conversation" && selected ? <Conversation session={selected} onBack={() => setTab("home")} onToast={setToast} onRefresh={sessionData.refresh} /> : activeTab === "home" ? <HomeScreen rows={sessionData.rows} loading={sessionData.loading} error={sessionData.error} onNew={() => setNewSessionOpen(true)} onOpen={openSession} onNavigate={setTab} /> : activeTab === "workspaces" ? <WorkspacesScreen groups={sessionData.groups} rows={sessionData.rows} onOpen={openSession} onNew={() => setNewSessionOpen(true)} /> : activeTab === "activity" ? <ActivityScreen rows={sessionData.rows} onOpen={openSession} /> : <SettingsScreen theme={theme} onTheme={setTheme} paired={paired} onRevoke={revoke} />}</main><MobileTabs active={activeTab} onNavigate={setTab} />{newSessionOpen && <NewSession onClose={() => setNewSessionOpen(false)} onCreated={(id) => { setNewSessionOpen(false); openSession(id); void sessionData.refresh(); }} />}{toast && <div className="toast" role="status"><Check size={16} /> {toast}</div>}</div>;
}

function Splash() { return <div className="splash"><BrandMark large /><div><strong>CodexPilot</strong><span>Getting things ready…</span></div></div>; }

function PairScreen({ error, onPair }: { error: string; onPair: (code: string) => Promise<void> }) {
  const [code, setCode] = useState(""); const [busy, setBusy] = useState(false);
  const submit = async (event: FormEvent) => { event.preventDefault(); if (!code.trim() || busy) return; setBusy(true); try { await onPair(code.trim()); } finally { setBusy(false); } };
  return <div className="pair-screen"><div className="pair-glow" /><div className="pair-card"><div className="pair-brand"><BrandMark large /><span>CodexPilot</span></div><p className="eyebrow">A QUIET BRIDGE TO YOUR WORKSTATION</p><h1>Your sessions, wherever you are.</h1><p className="muted pair-copy">Connect this device to your private CodexPilot service. Your conversations stay on your workstation.</p><form onSubmit={submit}><label htmlFor="pair-code">Device pairing code</label><input id="pair-code" value={code} onChange={(event) => setCode(event.target.value)} placeholder="Paste your code" autoComplete="one-time-code" autoFocus /><button className="primary-button primary-wide" type="submit" disabled={!code.trim() || busy}>{busy ? <LoaderCircle className="spin" size={17} /> : <><span>Connect this device</span><ArrowUpRight size={17} /></>}</button></form>{error && <p className="form-error"><CircleAlert size={15} /> {error}</p>}<div className="trust-note"><ShieldCheck size={17} /><span>Private by design · no conversation data is cached offline</span></div></div></div>;
}

function DesktopNav({ active, rows, selectedId, onSelect, onNavigate, onNew }: { active: Tab; rows: SessionView[]; selectedId: string; onSelect: (id: string) => void; onNavigate: (tab: Tab) => void; onNew: () => void }) {
  const recent = rows.slice().sort((a, b) => String(b.thread.updatedAt || "").localeCompare(String(a.thread.updatedAt || ""))).slice(0, 4);
  return <aside className="desktop-nav"><div className="nav-brand"><BrandMark /><div><strong>CodexPilot</strong><span>Your calm command center</span></div></div><button className="new-session-button" onClick={onNew}><Plus size={17} /> New session</button><nav className="primary-nav" aria-label="Main navigation"><NavButton icon={<Home size={18} />} label="Home" active={active === "home"} onClick={() => onNavigate("home")} /><NavButton icon={<LayoutGrid size={18} />} label="Workspaces" active={active === "workspaces"} onClick={() => onNavigate("workspaces")} count={rows.length || undefined} /><NavButton icon={<ActivityIcon size={18} />} label="Activity" active={active === "activity"} onClick={() => onNavigate("activity")} /><NavButton icon={<Settings size={18} />} label="Settings" active={active === "settings"} onClick={() => onNavigate("settings")} /></nav><div className="nav-recent"><div className="nav-section-label"><span>RECENT</span><MoreHorizontal size={15} /></div>{recent.length ? recent.map((row) => <button className={`nav-session ${selectedId === String(row.thread.id) ? "selected" : ""}`} key={String(row.thread.id)} onClick={() => onSelect(String(row.thread.id))}><StatusDot status={statusFor(row.thread)} /><span>{titleFor(row.thread)}</span></button>) : <p className="nav-empty">Your conversations will appear here.</p>}</div><div className="nav-footer"><span><ShieldCheck size={14} /> Private connection</span><span className="nav-version">CodexPilot · local</span></div></aside>;
}
function NavButton({ icon, label, active, onClick, count }: { icon: React.ReactNode; label: string; active: boolean; onClick: () => void; count?: number }) { return <button className={`nav-button ${active ? "active" : ""}`} onClick={onClick}>{icon}<span>{label}</span>{count ? <small>{count}</small> : null}</button>; }
function MobileTabs({ active, onNavigate }: { active: Tab; onNavigate: (tab: Tab) => void }) { return <nav className={`mobile-tabs ${active === "conversation" ? "hidden" : ""}`} aria-label="Mobile navigation"><NavButton icon={<Home size={19} />} label="Home" active={active === "home"} onClick={() => onNavigate("home")} /><NavButton icon={<LayoutGrid size={19} />} label="Workspaces" active={active === "workspaces"} onClick={() => onNavigate("workspaces")} /><NavButton icon={<ActivityIcon size={19} />} label="Activity" active={active === "activity"} onClick={() => onNavigate("activity")} /><NavButton icon={<Settings size={19} />} label="Settings" active={active === "settings"} onClick={() => onNavigate("settings")} /></nav>; }

function AppHeader({ tab, selected, loading, error, onRefresh, onTheme, theme }: { tab: Tab; selected?: Json; loading: boolean; error: string; onRefresh: () => void; onTheme: () => void; theme: "dark" | "light" }) {
  const titles: Record<Tab, [string, string]> = { home: ["Home", "Your sessions at a glance"], workspaces: ["Workspaces", "Every project, right where you left it"], activity: ["Activity", "A calm view of what needs your attention"], settings: ["Settings", "Make Pilot feel like yours"], conversation: [titleFor(selected || {}), "Conversation"] };
  const [title, subtitle] = titles[tab];
  return <header className="topbar"><div className="topbar-title"><span>{title}</span><small>{tab === "conversation" && selected?.cwd ? workspaceName(String(selected.cwd)) : subtitle}</small></div><div className="top-actions"><span className={`connection-pill ${error ? "attention" : ""}`}><span className="connection-dot" />{error ? "Needs attention" : "Connected"}</span><button className="icon-button" onClick={onRefresh} disabled={loading} aria-label="Refresh sessions"><RefreshCw size={17} className={loading ? "spin" : ""} /></button><button className="icon-button" onClick={onTheme} aria-label="Toggle theme">{theme === "dark" ? <Sun size={17} /> : <Moon size={17} />}</button></div></header>;
}
function StatusDot({ status }: { status: StatusKind }) { return <span className={`status-dot ${status}`} title={statusLabel(status)} />; }
function StatusChip({ status }: { status: StatusKind }) { return <span className={`status-chip ${status}`}><StatusDot status={status} />{statusLabel(status)}</span>; }
function ErrorBanner({ message, onRetry }: { message: string; onRetry: () => void }) { return <div className="error-banner"><CircleAlert size={16} /><span>{message}</span><button onClick={onRetry}>Retry</button></div>; }

function HomeScreen({ rows, loading, error, onNew, onOpen, onNavigate }: { rows: SessionView[]; loading: boolean; error: string; onNew: () => void; onOpen: (id: string) => void; onNavigate: (tab: Tab) => void }) {
  const running = rows.filter((row) => statusFor(row.thread) === "running"); const attention = rows.filter((row) => ["approval", "error"].includes(statusFor(row.thread))); const recent = rows.slice().sort((a, b) => String(b.thread.updatedAt || b.thread.createdAt || "").localeCompare(String(a.thread.updatedAt || a.thread.createdAt || ""))).slice(0, 5);
  return <section className="screen home-screen"><div className="screen-intro home-intro"><div className="intro-kicker"><span className="mini-orbit"><Sparkles size={12} /></span> PRIVATE WORKSTATION</div><h1>Hey, Pilot.</h1><p>Everything is in its place. Pick up where you left off.</p></div><section className="welcome-card"><div className="welcome-copy"><div className="welcome-mark"><BrandMark /></div><div><span className="card-kicker">READY WHEN YOU ARE</span><h2>What are we building today?</h2><p>Start a fresh conversation in any workspace, or return to one already in motion.</p></div></div><button className="primary-button" onClick={onNew}><Plus size={17} /> New session</button></section><div className="home-stats"><StatCard icon={<ActivityIcon size={17} />} label="In motion" value={running.length} tone="lavender" /><StatCard icon={<Bell size={17} />} label="Needs you" value={attention.length} tone="gold" /><StatCard icon={<MessageCircle size={17} />} label="Conversations" value={rows.length} tone="green" /></div>{attention.length > 0 && <section className="home-section"><SectionHeading title="Needs your attention" action="See activity" onAction={() => onNavigate("activity")} /><div className="attention-grid">{attention.slice(0, 2).map((row) => <SessionCard key={String(row.thread.id)} row={row} onOpen={onOpen} featured />)}</div></section>}{running.length > 0 && <section className="home-section"><SectionHeading title="In motion" action="See all" onAction={() => onNavigate("activity")} /><div className="session-grid">{running.slice(0, 3).map((row) => <SessionCard key={String(row.thread.id)} row={row} onOpen={onOpen} />)}</div></section>}<section className="home-section"><SectionHeading title="Recently active" action="All workspaces" onAction={() => onNavigate("workspaces")} />{loading && !rows.length ? <LoadingRows /> : recent.length ? <div className="recent-list">{recent.map((row) => <SessionRowCard key={String(row.thread.id)} row={row} onOpen={onOpen} />)}</div> : <EmptyState icon={<Compass size={23} />} title="A clean slate" text={error ? "Reconnect to discover your sessions." : "Start a session and your conversations will live here."} action="Start a session" onAction={onNew} />}</section></section>;
}
function StatCard({ icon, label, value, tone }: { icon: React.ReactNode; label: string; value: number; tone: string }) { return <div className={`stat-card ${tone}`}><span className="stat-icon">{icon}</span><div><strong>{value}</strong><span>{label}</span></div></div>; }
function SectionHeading({ title, action, onAction }: { title: string; action?: string; onAction?: () => void }) { return <div className="section-heading"><h2>{title}</h2>{action && onAction && <button onClick={onAction}>{action}<ArrowUpRight size={14} /></button>}</div>; }
function SessionCard({ row, onOpen, featured = false }: { row: SessionView; onOpen: (id: string) => void; featured?: boolean }) { const status = statusFor(row.thread); return <button className={`session-card-large ${featured ? "featured" : ""}`} onClick={() => onOpen(String(row.thread.id))}><div className="session-card-top"><span className="workspace-label"><Folder size={14} />{workspaceName(row.cwd)}</span><StatusChip status={status} /></div><h3>{titleFor(row.thread)}</h3><p>{previewFor(row.thread)}</p><div className="session-card-bottom"><span>{statusDescription(status)}</span><span>{latestActivity(row.thread)}</span></div></button>; }
function SessionRowCard({ row, onOpen }: { row: SessionView; onOpen: (id: string) => void }) { const status = statusFor(row.thread); return <button className="session-row-card" onClick={() => onOpen(String(row.thread.id))}><span className="session-row-icon"><MessageCircle size={17} /></span><span className="session-row-copy"><strong>{titleFor(row.thread)}</strong><small>{workspaceName(row.cwd)} · {previewFor(row.thread)}</small></span><span className="session-row-meta"><StatusDot status={status} /><small>{latestActivity(row.thread)}</small></span><ChevronRight size={17} className="row-arrow" /></button>; }

function WorkspacesScreen({ groups, rows, onOpen, onNew }: { groups: Record<string, SessionRow[]>; rows: SessionView[]; onOpen: (id: string) => void; onNew: () => void }) {
  const [query, setQuery] = useState(""); const [expanded, setExpanded] = useState<Set<string>>(() => new Set(Object.keys(groups).slice(0, 3)));
  const filtered = Object.entries(groups).filter(([cwd, entries]) => !query.trim() || cwd.toLowerCase().includes(query.toLowerCase()) || entries.some((entry) => titleFor(entry.thread).toLowerCase().includes(query.toLowerCase())));
  useEffect(() => { setExpanded((current) => new Set([...current].filter((cwd) => groups[cwd]))); }, [groups]);
  return <section className="screen workspaces-screen"><div className="screen-intro split-intro"><div><div className="intro-kicker"><Folder size={13} /> YOUR WORKSPACES</div><h1>Where the work lives.</h1><p>{rows.length ? `${rows.length} conversations across ${Object.keys(groups).length} ${Object.keys(groups).length === 1 ? "workspace" : "workspaces"}.` : "Your connected workspaces will appear here."}</p></div><button className="primary-button compact-button" onClick={onNew}><Plus size={17} /><span>New session</span></button></div><div className="search-box"><Search size={17} /><input value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Search workspaces or sessions" aria-label="Search workspaces or sessions" />{query && <button onClick={() => setQuery("")} aria-label="Clear search"><X size={15} /></button>}</div><div className="workspace-stack">{filtered.map(([cwd, entries]) => { const isOpen = expanded.has(cwd); const workspaceStatus = entries.some((entry) => statusFor(entry.thread) === "running") ? "running" : entries.some((entry) => statusFor(entry.thread) === "approval") ? "approval" : "idle"; return <section className={`workspace-panel ${isOpen ? "open" : ""}`} key={cwd}><button className="workspace-panel-head" onClick={() => setExpanded((current) => { const next = new Set(current); if (next.has(cwd)) next.delete(cwd); else next.add(cwd); return next; })}><span className="workspace-icon"><Folder size={18} /></span><span className="workspace-panel-copy"><strong>{workspaceName(cwd)}</strong><small>{cwd}</small></span><span className="workspace-panel-meta"><StatusDot status={workspaceStatus as StatusKind} /><span>{entries.length} {entries.length === 1 ? "session" : "sessions"}</span><ChevronDown size={17} className="workspace-chevron" /></span></button>{isOpen && <div className="workspace-sessions">{entries.map((entry) => <SessionRowCard key={String(entry.thread.id)} row={{ cwd, ...entry }} onOpen={onOpen} />)}</div>}</section>; })}{!filtered.length && <EmptyState icon={<Search size={23} />} title="No matches" text="Try a workspace name or conversation title." />}</div><p className="screen-footnote"><ShieldCheck size={14} /> Historical sessions are read-only. New sessions are always explicit.</p></section>;
}

function ActivityScreen({ rows, onOpen }: { rows: SessionView[]; onOpen: (id: string) => void }) {
  const attention = rows.filter((row) => ["approval", "error", "disconnected"].includes(statusFor(row.thread))); const inMotion = rows.filter((row) => statusFor(row.thread) === "running"); const recent = rows.slice().sort((a, b) => String(b.thread.updatedAt || b.thread.createdAt || "").localeCompare(String(a.thread.updatedAt || a.thread.createdAt || ""))).slice(0, 8);
  return <section className="screen activity-screen"><div className="screen-intro"><div className="intro-kicker"><ActivityIcon size={13} /> LIVE PULSE</div><h1>What’s happening.</h1><p>A simple view of the sessions that are moving, waiting, or need a second look.</p></div><div className="activity-summary"><div><span className="summary-number">{inMotion.length}</span><span>in motion</span></div><div><span className="summary-number">{attention.length}</span><span>need you</span></div><div><span className="summary-number">{rows.length}</span><span>total</span></div></div>{attention.length > 0 && <section className="activity-section"><SectionHeading title="Needs attention" /><div className="activity-list">{attention.map((row) => <ActivitySession key={String(row.thread.id)} row={row} onOpen={onOpen} />)}</div></section>}{inMotion.length > 0 && <section className="activity-section"><SectionHeading title="In motion" /><div className="activity-list">{inMotion.map((row) => <ActivitySession key={String(row.thread.id)} row={row} onOpen={onOpen} />)}</div></section>}<section className="activity-section"><SectionHeading title="Recent activity" /><div className="activity-list">{recent.length ? recent.map((row) => <ActivitySession key={String(row.thread.id)} row={row} onOpen={onOpen} />) : <EmptyState icon={<ActivityIcon size={23} />} title="Nothing to report" text="Your session activity will appear here." />}</div></section></section>;
}
function ActivitySession({ row, onOpen }: { row: SessionView; onOpen: (id: string) => void }) { const status = statusFor(row.thread); return <button className="activity-session" onClick={() => onOpen(String(row.thread.id))}><span className={`activity-session-icon ${status}`}><StatusDot status={status} /></span><span className="activity-session-copy"><strong>{titleFor(row.thread)}</strong><small>{workspaceName(row.cwd)} · {statusDescription(status)}</small></span><span className="activity-session-time">{latestActivity(row.thread)}</span><ChevronRight size={17} /></button>; }

function SettingsScreen({ theme, onTheme, paired, onRevoke }: { theme: "dark" | "light"; onTheme: (theme: "dark" | "light") => void; paired: boolean; onRevoke: () => void }) {
  const standalone = window.matchMedia?.("(display-mode: standalone)").matches || (window.navigator as Navigator & { standalone?: boolean }).standalone;
  return <section className="screen settings-screen"><div className="screen-intro"><div className="intro-kicker"><Settings size={13} /> YOUR PILOT</div><h1>Make it yours.</h1><p>A few quiet settings for a calmer way to work.</p></div><div className="settings-group"><p className="settings-label">APPEARANCE</p><div className="setting-card theme-setting"><div className="setting-leading"><span className="setting-icon"><Moon size={17} /></span><span><strong>Theme</strong><small>Choose how Pilot looks on this device.</small></span></div><div className="theme-toggle"><button className={theme === "dark" ? "selected" : ""} onClick={() => onTheme("dark")}><Moon size={14} /> Dark</button><button className={theme === "light" ? "selected" : ""} onClick={() => onTheme("light")}><Sun size={14} /> Light</button></div></div></div><div className="settings-group"><p className="settings-label">CONNECTION</p><div className="setting-card"><div className="setting-leading"><span className="setting-icon success"><Wifi size={17} /></span><span><strong>Private workstation</strong><small>{paired ? "Connected and paired" : "Pairing required"}</small></span></div><span className="setting-value success-text">{paired ? "Secure" : "Offline"}</span></div><div className="setting-card"><div className="setting-leading"><span className="setting-icon"><ShieldCheck size={17} /></span><span><strong>Native Codex controls</strong><small>Approvals and sandbox policy stay with Codex.</small></span></div><span className="setting-value">Protected</span></div></div><div className="settings-group"><p className="settings-label">ON YOUR IPHONE</p><div className="install-card"><span className="install-icon"><Sparkles size={18} /></span><div><strong>{standalone ? "Pilot is on your Home Screen" : "Make Pilot feel at home"}</strong><p>{standalone ? "You are using the installed app experience." : "In Safari, tap Share, then Add to Home Screen for a focused full-screen experience."}</p></div></div></div><div className="settings-group danger-group"><p className="settings-label">DEVICE ACCESS</p><div className="setting-card danger-card"><div className="setting-leading"><span className="setting-icon danger"><WifiOff size={17} /></span><span><strong>Revoke this device</strong><small>Ends this device’s access. Pairing again requires a new local code.</small></span></div><button className="danger-button" onClick={onRevoke}>Revoke</button></div></div><p className="settings-footer">CodexPilot · private, local, and built for your workflow.</p></section>;
}

function SessionFacts({ thread }: { thread: Json }) { const model = thread.model || thread.modelName || thread.modelProvider; const reasoning = thread.reasoningEffort || thread.reasoning?.effort; const usage = thread.tokenUsage || thread.usage; const tokens = usage && (usage.totalTokens ?? usage.total ?? (usage.inputTokens || usage.outputTokens)); const facts = [model && `Model ${model}`, reasoning && `Reasoning ${reasoning}`, tokens && `${tokens.toLocaleString?.() || tokens} tokens`].filter(Boolean); return facts.length ? <div className="session-facts">{facts.map((fact) => <span key={String(fact)}>{fact}</span>)}</div> : null; }

function Conversation({ session, onBack, onToast, onRefresh }: { session: SessionView; onBack: () => void; onToast: (message: string) => void; onRefresh: () => void }) {
  const [history, setHistory] = useState<any[]>([]); const [loading, setLoading] = useState(true); const [error, setError] = useState(""); const [live, setLive] = useState<StatusKind>(); const [activeTurn, setActiveTurn] = useState(""); const [stream, setStream] = useState(""); const [activities, setActivities] = useState<Json[]>([]); const [composer, setComposer] = useState(""); const [sending, setSending] = useState(false); const [showJump, setShowJump] = useState(false);
  const endRef = useRef<HTMLDivElement>(null); const shouldStick = useRef(true); const thread = session.thread; const threadId = String(thread.id); const messages = useMemo(() => historyMessages(history), [history]); const state = statusFor(thread, live);
  const load = useCallback(async () => { setLoading(true); try { const data = await api<any[]>(`/sessions/${encodeURIComponent(threadId)}/history`); setHistory(data); setError(""); } catch (caught) { setError(caught instanceof Error ? caught.message : "History unavailable"); } finally { setLoading(false); } }, [threadId]);
  useEffect(() => { setLive(undefined); setActiveTurn(""); setStream(""); setActivities([]); shouldStick.current = true; void load(); }, [load]);
  useEffect(() => {
    if (!session.loadedOnDaemon) return;
    const socket = new WebSocket(`${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/api/events/${encodeURIComponent(threadId)}`);
    socket.onmessage = (message) => { try { const event = JSON.parse(message.data) as Json; const method = String(event.method || ""); if (method === "pilot/disconnected") { setLive("disconnected"); return; } if (method === "pilot/event-gap") { setActivities((items) => [...items.slice(-4), event]); void load(); return; } if (method.includes("approval") || method.includes("requestApproval")) { setLive("approval"); setActivities((items) => [...items.slice(-4), event]); return; } if (method === "turn/started") { const id = event.params?.turn?.id || event.params?.turnId; if (id) setActiveTurn(id); setLive("running"); return; } if (method === "turn/completed") { setLive("idle"); setActiveTurn(""); setStream(""); void load(); return; } if (method.includes("status") || method === "thread/status/changed") { const type = event.params?.status?.type || event.params?.thread?.status?.type; if (type === "idle") setLive("idle"); else if (type === "active" || type === "running") setLive("running"); else if (type === "systemError") setLive("error"); return; } const text = eventText(event); if (text && (method.includes("delta") || method.includes("message"))) { setStream((value) => value + text); setLive("running"); } if (method.includes("execution") || method.includes("file") || method.includes("tool")) setActivities((items) => [...items.slice(-4), event]); } catch { setError("A live event could not be read. Refresh to reconcile history."); } };
    socket.onerror = () => setLive("disconnected"); return () => socket.close();
  }, [session.loadedOnDaemon, threadId, load]);
  useEffect(() => { if (shouldStick.current) endRef.current?.scrollIntoView({ behavior: "smooth" }); }, [messages.length, stream, activities.length]);
  const submit = async (event: FormEvent) => { event.preventDefault(); const text = composer.trim(); if (!text || sending) return; setSending(true); setError(""); try { if (state === "running" || state === "approval") { if (!activeTurn) throw new Error("No exact active turn is available yet"); await api(`/sessions/${encodeURIComponent(threadId)}/turns/${encodeURIComponent(activeTurn)}/steer`, { method: "POST", body: JSON.stringify({ text }) }); } else { const result = await api<Json>(`/sessions/${encodeURIComponent(threadId)}/turns`, { method: "POST", body: JSON.stringify({ text }) }); setActiveTurn(result.turn?.id || ""); setLive("running"); } setComposer(""); shouldStick.current = true; } catch (caught) { setError(caught instanceof Error ? caught.message : "Task was refused"); } finally { setSending(false); } };
  const stop = async () => { if (!activeTurn) return; setSending(true); try { await api(`/sessions/${encodeURIComponent(threadId)}/turns/${encodeURIComponent(activeTurn)}/interrupt`, { method: "POST" }); onToast("Interrupt requested for this turn."); } catch (caught) { setError(caught instanceof Error ? caught.message : "Interrupt was refused"); } finally { setSending(false); } };
  return <section className="conversation-screen"><div className="conversation-header"><button className="back-button" onClick={onBack}><ArrowLeft size={18} /><span>Back</span></button><div className="conversation-title"><span>{titleFor(thread)}</span><small>{workspaceName(session.cwd)}{!session.loadedOnDaemon ? " · History" : ""}</small></div><div className="conversation-actions"><StatusChip status={state} /><button className="icon-button" aria-label="More conversation options"><MoreHorizontal size={19} /></button></div></div><div className="conversation-body"><div className="conversation-context"><div className="context-line"><span className="context-workspace"><Folder size={14} /> {workspaceName(session.cwd)}</span><span className="context-separator">/</span><span>{session.loadedOnDaemon ? "Live session" : "Stored history"}</span></div><h1>{titleFor(thread)}</h1><p title={session.cwd}>{session.cwd}</p><SessionFacts thread={thread} /></div>{error && <ErrorBanner message={error} onRetry={load} />}<div className="message-scroll" onScroll={(event) => { const node = event.currentTarget; const nearBottom = node.scrollHeight - node.scrollTop - node.clientHeight < 100; shouldStick.current = nearBottom; setShowJump(!nearBottom); }}>{loading ? <div className="loading-card"><span className="loading-orb"><LoaderCircle className="spin" size={19} /></span><span>Loading conversation…</span></div> : messages.length ? messages.map((message) => <MessageBubble key={message.id} message={message} onToast={onToast} />) : <div className="conversation-empty"><div className="empty-orbit small"><Sparkles size={21} /></div><h2>A fresh page</h2><p className="muted">Send a task when you’re ready. Native approvals stay with your Codex TUI.</p></div>}{stream && <MessageBubble message={{ id: "live", role: "assistant", text: stream }} live onToast={onToast} />}{activities.length > 0 && <div className="activity-stack">{activities.map((item, index) => <ActivityEvent key={`${item.method}-${index}`} event={item} />)}</div>}<div ref={endRef} /></div>{showJump && <button className="jump-button" onClick={() => { shouldStick.current = true; setShowJump(false); endRef.current?.scrollIntoView({ behavior: "smooth" }); }}><ChevronDown size={16} /> Latest</button>}{!session.loadedOnDaemon ? <div className="locked-composer"><Archive size={17} /><span>This stored session is read-only. Unloaded-session resume is intentionally disabled.</span></div> : <form className="composer-wrap" onSubmit={submit}><div className="composer"><textarea value={composer} onChange={(event) => setComposer(event.target.value)} placeholder={state === "running" ? "Steer the active turn…" : "Ask Codex anything…"} rows={1} onKeyDown={(event) => { if (event.key === "Enter" && !event.shiftKey) { event.preventDefault(); void submit(event); } }} /><div className="composer-foot"><span><Zap size={14} /> Exact-turn actions only</span><div>{state === "running" || state === "approval" ? <button type="button" className="stop-button" onClick={stop} disabled={!activeTurn || sending}><Square size={12} fill="currentColor" /> Interrupt</button> : <span className="composer-hint">Enter to send · Shift + Enter for a new line</span>}<button className="send-button" type="submit" disabled={!composer.trim() || sending || state === "approval"}>{sending ? <LoaderCircle className="spin" size={17} /> : <Send size={17} />}</button></div></div></div></form>}<div className="chat-footnote"><span><ShieldCheck size={14} /> Native approvals stay in Codex</span><button onClick={onRefresh}><RefreshCw size={13} /> Refresh</button></div></div></section>;
}

function MessageBubble({ message, live, onToast }: { message: MessageData; live?: boolean; onToast: (message: string) => void }) { const copy = async () => { await navigator.clipboard?.writeText(message.text); onToast("Copied to clipboard"); }; return <article className={`message-row ${message.role}`}><div className="message-avatar">{message.role === "user" ? <span>Y</span> : message.role === "tool" ? <Terminal size={15} /> : <BrandMark />}</div><div className="message-content">{message.label && <div className="activity-label"><Code2 size={13} /> {prettyActivityLabel(message.label)}</div>}<div className="message-bubble"><ReactMarkdown remarkPlugins={[remarkGfm]} components={{ code({ className, children, ...props }) { const inline = !className; return inline ? <code className="inline-code" {...props}>{children}</code> : <pre className="code-block"><code className={className} {...props}>{children}</code><button className="copy-code" onClick={() => { void navigator.clipboard?.writeText(String(children).replace(/\n$/, "")); onToast("Code copied"); }} aria-label="Copy code"><Copy size={14} /></button></pre>; } }}>{message.text}</ReactMarkdown>{live && <span className="typing-caret" />}</div><button className="copy-message" onClick={() => void copy()} aria-label="Copy message"><Clipboard size={13} /></button></div></article>; }
function ActivityEvent({ event }: { event: Json }) { const isGap = event.method === "pilot/event-gap"; const label = isGap ? "A few live events were missed" : prettyActivityLabel(String(event.method || "Native activity")); const detail = contentText(event.params?.message ?? event.params?.status?.type ?? event.params?.command ?? "Native Codex activity is available in this session."); return <details className="activity-event"><summary><span className="activity-event-icon"><Terminal size={15} /></span><span><strong>{label}</strong><small>{detail}</small></span><ChevronDown size={15} /></summary><div className="activity-event-body">{detail}</div></details>; }
function EmptyState({ icon, title, text, action, onAction }: { icon: React.ReactNode; title: string; text: string; action?: string; onAction?: () => void }) { return <div className="empty-state"><span className="empty-state-icon">{icon}</span><h2>{title}</h2><p>{text}</p>{action && onAction && <button className="secondary-button" onClick={onAction}>{action}<ArrowUpRight size={15} /></button>}</div>; }
function LoadingRows() { return <div className="loading-rows"><span /><span /><span /></div>; }

function NewSession({ onClose, onCreated }: { onClose: () => void; onCreated: (id: string) => void }) {
  const [cwd, setCwd] = useState(""); const [error, setError] = useState(""); const [busy, setBusy] = useState(false);
  const submit = async (event: FormEvent) => { event.preventDefault(); setBusy(true); try { const data = await api<Json>("/sessions", { method: "POST", body: JSON.stringify({ cwd: cwd.trim() || null }) }); if (data.id) onCreated(data.id); else throw new Error("The daemon returned no session id"); } catch (caught) { setError(caught instanceof Error ? caught.message : "Could not create session"); } finally { setBusy(false); } };
  return <div className="modal-backdrop" role="presentation" onMouseDown={(event) => { if (event.currentTarget === event.target) onClose(); }}><div className="modal-card" role="dialog" aria-modal="true" aria-labelledby="new-session-title"><button className="modal-close icon-button" onClick={onClose} aria-label="Close"><X size={18} /></button><div className="modal-mark"><BrandMark /></div><p className="eyebrow">NEW CONVERSATION</p><h2 id="new-session-title">Choose a workspace</h2><p className="muted">Start a new native Codex session. Existing sessions are never resumed automatically.</p><form onSubmit={submit}><label htmlFor="cwd">Absolute directory path</label><input id="cwd" value={cwd} onChange={(event) => setCwd(event.target.value)} placeholder="/home/you/project" autoFocus /><div className="modal-actions"><button type="button" className="secondary-button" onClick={onClose}>Cancel</button><button type="submit" className="primary-button" disabled={busy}>{busy ? <LoaderCircle className="spin" size={16} /> : <Plus size={16} />} Create session</button></div></form>{error && <p className="form-error"><CircleAlert size={15} /> {error}</p>}</div></div>;
}

export default App;
