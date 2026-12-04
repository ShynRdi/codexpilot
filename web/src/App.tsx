import { FormEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  Activity as ActivityIcon,
  Archive,
  ArrowLeft,
  ArrowUpRight,
  BarChart3,
  Bell,
  Check,
  ChevronDown,
  ChevronRight,
  CircleAlert,
  Clipboard,
  Command as CommandIcon,
  Code2,
  Compass,
  Copy,
  Folder,
  Gauge,
  History,
  Home,
  LayoutGrid,
  LoaderCircle,
  MessageCircle,
  MoreHorizontal,
  Moon,
  Paperclip,
  Plus,
  RefreshCw,
  Server,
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
import { CommandPalette } from "./components/CommandPalette";
import { fallbackCommands, NativeCommand } from "./lib/nativeCommands";
import { defaultModel, effortIsSupported, modelForSelection, NativeModel, normalizeModelCatalog, readableEffortLabel } from "./lib/modelCatalog";

type Json = Record<string, any>;
type StatusKind = "idle" | "running" | "approval" | "error" | "disconnected" | "unknown";
type SessionRow = { loadedOnDaemon: boolean; thread: Json };
type SessionView = SessionRow & { cwd: string };
type MessageData = { id: string; role: "user" | "assistant" | "tool"; text: string; label?: string };
type Tab = "home" | "workspaces" | "activity" | "usage" | "settings" | "conversation";
type CapabilityResponse = { commands?: NativeCommand[] };
type ApprovalRequest = { requestId: string | number; nativeMethod: string; threadId: string; turnId: string; itemId?: string; command?: string; cwd?: string; reason?: string; kind?: string; grantRoot?: string; availableDecisions?: string[]; respondable?: boolean };
type DraftAttachment = { file: File; url: string };
type UsagePayload = { collectedAt: number; native: { usage: Json; rateLimits: Json }; analytics: Json; host: Json };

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
  const [commands, setCommands] = useState<NativeCommand[]>(fallbackCommands);
  const authorized = paired === true;
  const sessionData = useSessions(authorized);
  const selected = sessionData.rows.find((row) => String(row.thread.id) === selectedId);

  useEffect(() => { api<{ paired: boolean }>("/auth/state").then((data) => setPaired(data.paired)).catch(() => setPaired(false)); }, []);
  useEffect(() => { if (!authorized) return; api<CapabilityResponse>("/capabilities").then((data) => { if (data.commands?.length) setCommands(data.commands); }).catch(() => undefined); }, [authorized]);
  useEffect(() => { document.documentElement.dataset.theme = theme; localStorage.setItem("codexpilot-theme", theme); }, [theme]);
  useEffect(() => { const handler = (event: Event) => { const id = (event as CustomEvent<string>).detail; if (id) { setSelectedId(id); setTab("conversation"); } }; window.addEventListener("codexpilot:open-session", handler); return () => window.removeEventListener("codexpilot:open-session", handler); }, []);
  useEffect(() => { if (!selected && sessionData.rows[0]) setSelectedId(String(sessionData.rows[0].thread.id)); }, [selected, sessionData.rows]);
  useEffect(() => { if (!toast) return; const timer = window.setTimeout(() => setToast(""), 3000); return () => window.clearTimeout(timer); }, [toast]);
  useEffect(() => { if (tab === "conversation") window.scrollTo({ top: 0, behavior: "auto" }); }, [tab, selectedId]);

  const openSession = (id: string) => { setSelectedId(id); setTab("conversation"); };
  const pair = async (code: string) => { try { await api("/auth/pair", { method: "POST", body: JSON.stringify({ code }) }); setPaired(true); setPairError(""); } catch (caught) { setPairError(caught instanceof Error ? caught.message : "Pairing failed"); } };
  const revoke = async () => { if (!window.confirm("Revoke this device pairing? You will need a new local pairing code to connect again.")) return; try { await api("/auth/revoke", { method: "POST" }); setPaired(false); setToast("Device revoked. Pair again from the service code."); } catch (caught) { setToast(caught instanceof Error ? caught.message : "Could not revoke device"); } };

  if (paired === null) return <Splash />;
  if (!paired) return <PairScreen error={pairError} onPair={pair} />;
  const activeTab = tab === "conversation" && selected ? "conversation" : tab;
  return <div className="app-shell"><DesktopNav active={activeTab} rows={sessionData.rows} selectedId={selectedId} onSelect={openSession} onNavigate={setTab} onNew={() => setNewSessionOpen(true)} /><main className={`main-panel ${activeTab === "conversation" ? "is-conversation" : ""}`}>{activeTab !== "conversation" && <AppHeader tab={activeTab} selected={selected?.thread} loading={sessionData.loading} error={sessionData.error} onRefresh={sessionData.refresh} onTheme={() => setTheme(theme === "dark" ? "light" : "dark")} theme={theme} />}{sessionData.error && activeTab !== "conversation" && <ErrorBanner message={sessionData.error} onRetry={sessionData.refresh} />}{activeTab === "conversation" && selected ? <Conversation session={selected} commands={commands} onBack={() => setTab("home")} onToast={setToast} onRefresh={sessionData.refresh} /> : activeTab === "home" ? <HomeScreen rows={sessionData.rows} loading={sessionData.loading} error={sessionData.error} onNew={() => setNewSessionOpen(true)} onOpen={openSession} onNavigate={setTab} /> : activeTab === "workspaces" ? <WorkspacesScreen groups={sessionData.groups} rows={sessionData.rows} onOpen={openSession} onNew={() => setNewSessionOpen(true)} /> : activeTab === "activity" ? <ActivityScreen rows={sessionData.rows} onOpen={openSession} /> : activeTab === "usage" ? <UsageScreen /> : <SettingsScreen theme={theme} onTheme={setTheme} paired={paired} onRevoke={revoke} />}</main><MobileTabs active={activeTab} onNavigate={setTab} />{newSessionOpen && <NewSession onClose={() => setNewSessionOpen(false)} onCreated={(id) => { setNewSessionOpen(false); openSession(id); void sessionData.refresh(); }} />}{toast && <div className="toast" role="status"><Check size={16} /> {toast}</div>}</div>;
}

function Splash() { return <div className="splash"><BrandMark large /><div><strong>CodexPilot</strong><span>Getting things ready…</span></div></div>; }

function PairScreen({ error, onPair }: { error: string; onPair: (code: string) => Promise<void> }) {
  const [code, setCode] = useState(""); const [busy, setBusy] = useState(false);
  const submit = async (event: FormEvent) => { event.preventDefault(); if (!code.trim() || busy) return; setBusy(true); try { await onPair(code.trim()); } finally { setBusy(false); } };
  return <div className="pair-screen"><div className="pair-glow" /><div className="pair-card"><div className="pair-brand"><BrandMark large /><span>CodexPilot</span></div><p className="eyebrow">A QUIET BRIDGE TO YOUR WORKSTATION</p><h1>Your sessions, wherever you are.</h1><p className="muted pair-copy">Connect this device to your private CodexPilot service. Your conversations stay on your workstation.</p><form onSubmit={submit}><label htmlFor="pair-code">Device pairing code</label><input id="pair-code" value={code} onChange={(event) => setCode(event.target.value)} placeholder="Paste your code" autoComplete="one-time-code" autoFocus /><button className="primary-button primary-wide" type="submit" disabled={!code.trim() || busy}>{busy ? <LoaderCircle className="spin" size={17} /> : <><span>Connect this device</span><ArrowUpRight size={17} /></>}</button></form>{error && <p className="form-error"><CircleAlert size={15} /> {error}</p>}<div className="trust-note"><ShieldCheck size={17} /><span>Private by design · no conversation data is cached offline</span></div></div></div>;
}

function DesktopNav({ active, rows, selectedId, onSelect, onNavigate, onNew }: { active: Tab; rows: SessionView[]; selectedId: string; onSelect: (id: string) => void; onNavigate: (tab: Tab) => void; onNew: () => void }) {
  const recent = rows.slice().sort((a, b) => String(b.thread.updatedAt || "").localeCompare(String(a.thread.updatedAt || ""))).slice(0, 4);
  return <aside className="desktop-nav"><div className="nav-brand"><BrandMark /><div><strong>CodexPilot</strong><span>Your calm command center</span></div></div><button className="new-session-button" onClick={onNew}><Plus size={17} /> New session</button><nav className="primary-nav" aria-label="Main navigation"><NavButton icon={<Home size={18} />} label="Home" active={active === "home"} onClick={() => onNavigate("home")} /><NavButton icon={<LayoutGrid size={18} />} label="Workspaces" active={active === "workspaces"} onClick={() => onNavigate("workspaces")} count={rows.length || undefined} /><NavButton icon={<ActivityIcon size={18} />} label="Activity" active={active === "activity"} onClick={() => onNavigate("activity")} /><NavButton icon={<BarChart3 size={18} />} label="Usage" active={active === "usage"} onClick={() => onNavigate("usage")} /><NavButton icon={<Settings size={18} />} label="Settings" active={active === "settings"} onClick={() => onNavigate("settings")} /></nav><div className="nav-recent"><div className="nav-section-label"><span>RECENT</span><MoreHorizontal size={15} /></div>{recent.length ? recent.map((row) => <button className={`nav-session ${selectedId === String(row.thread.id) ? "selected" : ""}`} key={String(row.thread.id)} onClick={() => onSelect(String(row.thread.id))}><StatusDot status={statusFor(row.thread)} /><span>{titleFor(row.thread)}</span></button>) : <p className="nav-empty">Your conversations will appear here.</p>}</div><div className="nav-footer"><span><ShieldCheck size={14} /> Private connection</span><span className="nav-version">CodexPilot · local</span></div></aside>;
}
function NavButton({ icon, label, active, onClick, count }: { icon: React.ReactNode; label: string; active: boolean; onClick: () => void; count?: number }) { return <button className={`nav-button ${active ? "active" : ""}`} onClick={onClick}>{icon}<span>{label}</span>{count ? <small>{count}</small> : null}</button>; }
function MobileTabs({ active, onNavigate }: { active: Tab; onNavigate: (tab: Tab) => void }) { return <nav className={`mobile-tabs ${active === "conversation" ? "hidden" : ""}`} aria-label="Mobile navigation"><NavButton icon={<Home size={19} />} label="Home" active={active === "home"} onClick={() => onNavigate("home")} /><NavButton icon={<LayoutGrid size={19} />} label="Workspaces" active={active === "workspaces"} onClick={() => onNavigate("workspaces")} /><NavButton icon={<ActivityIcon size={19} />} label="Activity" active={active === "activity"} onClick={() => onNavigate("activity")} /><NavButton icon={<BarChart3 size={19} />} label="Usage" active={active === "usage"} onClick={() => onNavigate("usage")} /><NavButton icon={<Settings size={19} />} label="Settings" active={active === "settings"} onClick={() => onNavigate("settings")} /></nav>; }

function AppHeader({ tab, selected, loading, error, onRefresh, onTheme, theme }: { tab: Tab; selected?: Json; loading: boolean; error: string; onRefresh: () => void; onTheme: () => void; theme: "dark" | "light" }) {
  const titles: Record<Tab, [string, string]> = { home: ["Home", "Your sessions at a glance"], workspaces: ["Workspaces", "Every project, right where you left it"], activity: ["Activity", "A calm view of what needs your attention"], usage: ["Usage", "Native limits and observed engineering activity"], settings: ["Settings", "Make Pilot feel like yours"], conversation: [titleFor(selected || {}), "Conversation"] };
  const [title, subtitle] = titles[tab];
  return <header className="topbar"><div className="topbar-title"><span>{title}</span><small>{subtitle}</small></div><div className="top-actions"><QuickFind compact /><span className={`connection-pill ${error ? "attention" : ""}`}><span className="connection-dot" />{error ? "Needs attention" : "Connected"}</span><button className="icon-button" onClick={onRefresh} disabled={loading} aria-label="Refresh sessions"><RefreshCw size={17} className={loading ? "spin" : ""} /></button><button className="icon-button" onClick={onTheme} aria-label="Toggle theme">{theme === "dark" ? <Sun size={17} /> : <Moon size={17} />}</button></div></header>;
}
function QuickFind({ compact = false }: { compact?: boolean }) {
  const [open, setOpen] = useState(false); const [query, setQuery] = useState(""); const [rows, setRows] = useState<SessionView[]>([]); const [commands, setCommands] = useState<NativeCommand[]>(fallbackCommands);
  useEffect(() => { const keydown = (event: KeyboardEvent) => { if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") { event.preventDefault(); setOpen(true); } if (event.key === "Escape") setOpen(false); }; window.addEventListener("keydown", keydown); return () => window.removeEventListener("keydown", keydown); }, []);
  useEffect(() => { if (!open) return; Promise.all([api<{ workspaces: Record<string, SessionRow[]> }>("/sessions"), api<CapabilityResponse>("/capabilities")]).then(([sessions, capability]) => { setRows(Object.entries(sessions.workspaces || {}).flatMap(([cwd, entries]) => entries.map((entry) => ({ cwd, ...entry })))); if (capability.commands?.length) setCommands(capability.commands); }).catch(() => undefined); }, [open]);
  const normalized = query.trim().toLowerCase(); const results = useMemo(() => { if (!normalized) return rows.slice(0, 8).map((row) => ({ kind: "session", id: String(row.thread.id), label: titleFor(row.thread), detail: workspaceName(row.cwd) })); return rows.filter((row) => `${titleFor(row.thread)} ${row.cwd}`.toLowerCase().includes(normalized)).slice(0, 8).map((row) => ({ kind: "session", id: String(row.thread.id), label: titleFor(row.thread), detail: workspaceName(row.cwd) })).concat(commands.filter((command) => `${command.name} ${command.description}`.toLowerCase().includes(normalized)).slice(0, 6).map((command) => ({ kind: "command", id: command.name, label: `/${command.name}`, detail: command.description }))); }, [commands, normalized, rows]);
  const openSession = (id: string) => { window.dispatchEvent(new CustomEvent("codexpilot:open-session", { detail: id })); setOpen(false); setQuery(""); };
  return <><button className={`quick-find-trigger ${compact ? "compact" : ""}`} onClick={() => setOpen(true)} aria-label="Search sessions and commands" title="Search sessions and commands"><Search size={17} /><span>Find anything</span><kbd>⌘ K</kbd></button>{open && <div className="modal-backdrop quick-find-backdrop" role="presentation" onMouseDown={(event) => { if (event.currentTarget === event.target) setOpen(false); }}><div className="quick-find" role="dialog" aria-modal="true" aria-label="Quick find"><div className="quick-find-input"><Search size={18} /><input autoFocus value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Search sessions or commands…" aria-label="Search sessions and commands" /><kbd>esc</kbd></div><div className="quick-find-results">{results.length ? results.map((result) => <button key={`${result.kind}-${result.id}`} onClick={() => result.kind === "session" ? openSession(result.id) : setQuery(`/${result.id}`)}><span className="quick-find-kind">{result.kind === "session" ? <MessageCircle size={15} /> : <CommandIcon size={15} />}</span><span><strong>{result.label}</strong><small>{result.detail}</small></span><ChevronRight size={15} /></button>) : <p className="muted">No sessions or commands match that search.</p>}</div><div className="quick-find-foot"><span>Sessions, workspaces and verified commands</span><button onClick={() => setOpen(false)}>Close</button></div></div></div>}</>;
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

function UsageScreen() {
  const [range, setRange] = useState("7d");
  const [payload, setPayload] = useState<UsagePayload | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const load = useCallback(async () => {
    setLoading(true);
    setError("");
    const to = Math.floor(Date.now() / 1000);
    const days = range === "today" ? 1 : range === "30d" ? 30 : range === "all" ? 366 : 7;
    try { setPayload(await api<UsagePayload>(`/telemetry?from=${to - days * 86400}&to=${to}`)); }
    catch (caught) { setError(caught instanceof Error ? caught.message : "Usage data is unavailable"); }
    finally { setLoading(false); }
  }, [range]);
  useEffect(() => { void load(); }, [load]);
  const analytics = payload?.analytics || {};
  const totals = (analytics.totals || {}) as Json;
  const nativeUsage = (payload?.native?.usage || {}) as Json;
  const nativeSummary = (nativeUsage.summary || {}) as Json;
  const daily = Array.isArray(analytics.daily) ? analytics.daily as Json[] : [];
  const models = Array.isArray(analytics.byModel) ? analytics.byModel as Json[] : [];
  const workspaces = Array.isArray(analytics.byWorkspace) ? analytics.byWorkspace as Json[] : [];
  const rates = nativeRateBuckets(payload?.native?.rateLimits);
  const maxDaily = Math.max(1, ...daily.map((item) => Number(item.tokens || 0)));
  const warnings = rates.flatMap((rate) => [rate.rate.primary, rate.rate.secondary].filter(Boolean).map((window) => Number((window as Json).usedPercent)).filter((percent) => percent >= 80));
  return <section className="screen usage-screen"><div className="screen-intro split-intro"><div><div className="intro-kicker"><BarChart3 size={13} /> OBSERVED USAGE</div><h1>Know the shape of the work.</h1><p>Native account limits and locally observed turn telemetry, kept separate and clearly marked.</p></div><div className="usage-tools"><label className="range-select"><span>Range</span><select value={range} onChange={(event) => setRange(event.target.value)}><option value="today">Today</option><option value="7d">Last 7 days</option><option value="30d">Last 30 days</option><option value="all">All available</option></select></label>{payload && <div className="report-actions" aria-label="Export sanitized report"><button className="secondary-button" onClick={() => downloadUsageReport(payload, "json")}>JSON</button><button className="secondary-button" onClick={() => downloadUsageReport(payload, "csv")}>CSV</button><button className="secondary-button" onClick={() => downloadUsageReport(payload, "md")}>Markdown</button></div>}</div></div>{loading && <div className="usage-loading">Refreshing native telemetry…</div>}{error && <ErrorBanner message={error} onRetry={load} />}{payload && <><div className="usage-status"><span><span className="status-dot idle" /> Native data refreshed {formatRelative(payload.collectedAt)}</span><span>{analytics.coverage?.partial ? "Partial local coverage" : "Coverage available"}</span></div>{warnings.length > 0 && <div className="usage-alert"><CircleAlert size={15} /><span>A native limit window is at {Math.max(...warnings)}% used. This is an observation only; CodexPilot will not change models or retry work.</span></div>}<div className="usage-metrics"><UsageMetric label="Observed tokens" value={formatNumber(totals.totalTokens)} detail={nativeSummary.lifetimeTokens ? `Local only · native lifetime ${formatCompact(nativeSummary.lifetimeTokens)}` : "Per-turn native last totals"} /><UsageMetric label="Input tokens" value={formatNumber(totals.inputTokens)} detail="Includes cached input subset" /><UsageMetric label="Output tokens" value={formatNumber(totals.outputTokens)} detail="Reasoning is a reported subset" /><UsageMetric label="Observed turns" value={formatNumber(totals.turns)} detail="Lifecycle telemetry" /></div><section className="usage-section"><div className="section-heading"><h2>Account limits</h2><span className="muted">Native windows, not estimates</span></div>{rates.length ? <div className="rate-grid">{rates.map((rate) => <RateLimitCard key={rate.id} rate={rate.rate} label={rate.label} />)}</div> : <EmptyState icon={<Gauge size={23} />} title="Limits unavailable" text="The native account endpoint did not report a usable rate-limit bucket." />}</section><section className="usage-section analytics-grid"><div className="usage-chart-card"><div className="section-heading"><h2>Daily observed tokens</h2><span className="muted">UTC dates</span></div>{daily.length ? <div className="bar-chart" aria-label="Daily observed token chart">{daily.map((item) => <div className="bar-column" key={String(item.date)}><span className="bar-value">{formatCompact(item.tokens)}</span><div className="bar-track"><span style={{ height: `${Math.max(4, Number(item.tokens || 0) / maxDaily * 100)}%` }} /></div><small>{String(item.date).slice(5)}</small></div>)}</div> : <p className="muted chart-empty">No per-turn observations yet. Collection begins with the first verified token event.</p>}</div><div className="usage-chart-card"><div className="section-heading"><h2>By model</h2><span className="muted">Observed turns</span></div>{models.length ? <div className="rank-list">{models.slice(0, 6).map((item) => <div className="rank-row" key={String(item.model)}><span>{String(item.model)}</span><strong>{formatNumber(item.tokens)}</strong><small>{formatNumber(item.turns)} turns</small></div>)}</div> : <p className="muted chart-empty">Model attribution is unavailable for this range.</p>}</div></section><section className="usage-section analytics-grid"><div className="usage-chart-card"><div className="section-heading"><h2>By workspace</h2><span className="muted">Local names only</span></div>{workspaces.length ? <div className="rank-list">{workspaces.slice(0, 6).map((item) => <div className="rank-row" key={String(item.workspace)}><span>{String(item.workspace)}</span><strong>{formatNumber(item.tokens)}</strong><small>{formatNumber(item.turns)} turns</small></div>)}</div> : <p className="muted chart-empty">Workspace attribution begins after discovery refresh.</p>}</div><HostHealth host={payload.host} /></section><p className="screen-footnote"><ShieldCheck size={14} /> Telemetry stores metadata only. Prompts, responses, credentials and file contents are never written to analytics.</p></>}</section>;
}

function UsageMetric({ label, value, detail }: { label: string; value: string; detail: string }) { return <div className="usage-metric"><span>{label}</span><strong>{value}</strong><small>{detail}</small></div>; }

function nativeRateBuckets(value: Json | undefined): { id: string; label: string; rate: Json }[] {
  if (!value) return [];
  const buckets = value.rateLimitsByLimitId && typeof value.rateLimitsByLimitId === "object" ? Object.entries(value.rateLimitsByLimitId as Json) : [];
  if (buckets.length) return buckets.map(([id, rate]) => ({ id, label: String((rate as Json).limitName || id), rate: rate as Json }));
  return value.rateLimits ? [{ id: String(value.rateLimits.limitId || "native"), label: String(value.rateLimits.limitName || "Native allowance"), rate: value.rateLimits as Json }] : [];
}

function RateLimitCard({ rate, label }: { rate: Json; label: string }) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => { const timer = window.setInterval(() => setNow(Date.now()), 1000); return () => window.clearInterval(timer); }, []);
  const primary = (rate.primary || {}) as Json; const secondary = (rate.secondary || {}) as Json;
  return <article className="rate-card"><div className="rate-card-head"><div><strong>{label}</strong><small>{rate.planType ? `Plan ${rate.planType}` : "Native rate-limit bucket"}</small></div>{rate.rateLimitReachedType && <span className="rate-state warning-text">{String(rate.rateLimitReachedType)}</span>}</div><RateWindow label="Primary" window={primary} now={now} /><RateWindow label="Secondary" window={secondary} now={now} /></article>;
}

function RateWindow({ label, window: limit, now }: { label: string; window: Json; now: number }) { const percent = Number.isFinite(Number(limit.usedPercent)) ? Math.max(0, Math.min(100, Number(limit.usedPercent))) : null; const reset = Number(limit.resetsAt); const remaining = reset > 0 ? Math.max(0, reset * 1000 - now) : null; return <div className="rate-window"><div className="rate-window-head"><span>{label}</span><strong>{percent === null ? "Unavailable" : `${percent}% used`}</strong></div>{percent !== null && <div className="rate-track"><span style={{ width: `${percent}%` }} /></div>}<small>{limit.windowDurationMins ? `${limit.windowDurationMins} minute window` : "Window duration unavailable"}{remaining !== null ? ` · resets in ${formatDuration(remaining)}` : ""}</small></div>; }

function HostHealth({ host }: { host: Json }) { const memory = (host.memory || {}) as Json; return <div className="usage-chart-card host-card"><div className="section-heading"><h2><Server size={16} /> Workstation</h2><span className="status-chip idle"><span className="status-dot idle" /> {host.application || "Unknown"}</span></div><div className="host-grid"><span><small>Codex daemon</small><strong>{host.codexDaemonConnected ? "Connected" : "Unavailable"}</strong></span><span><small>Active sessions</small><strong>{formatNumber(host.activeSessions)}</strong></span><span><small>Uptime</small><strong>{host.uptimeSeconds ? formatDuration(Number(host.uptimeSeconds) * 1000) : "Unavailable"}</strong></span><span><small>Memory available</small><strong>{memory.availableBytes ? formatBytes(memory.availableBytes) : "Unavailable"}</strong></span></div><small className="muted">Codex {host.codexProtocolVersion || "unknown"} · telemetry {formatBytes(host.telemetryStorageBytes)}</small></div>; }

function downloadUsageReport(payload: UsagePayload, format: "json" | "csv" | "md") {
  const analytics = payload.analytics || {};
  const safe = { collectedAt: payload.collectedAt, range: analytics.range, coverage: analytics.coverage, totals: analytics.totals, daily: analytics.daily, byModel: analytics.byModel, byWorkspace: analytics.byWorkspace, outcomes: analytics.outcomes, host: payload.host };
  let body = "";
  let mime = "text/plain";
  if (format === "json") { body = JSON.stringify(safe, null, 2); mime = "application/json"; }
  else if (format === "md") { body = `# CodexPilot observed usage\n\nCollected: ${new Date(payload.collectedAt * 1000).toISOString()}\n\n## Totals\n\n- Observed tokens: ${formatNumber(analytics.totals?.totalTokens)}\n- Input tokens: ${formatNumber(analytics.totals?.inputTokens)}\n- Output tokens: ${formatNumber(analytics.totals?.outputTokens)}\n- Turns: ${formatNumber(analytics.totals?.turns)}\n\nCoverage: ${analytics.coverage?.partial ? "partial" : "available"}. This report contains derived metadata only.\n`; mime = "text/markdown"; }
  else { const rows = Array.isArray(analytics.daily) ? analytics.daily as Json[] : []; body = ["date,tokens,turns", ...rows.map((row) => `${csvCell(row.date)},${csvCell(row.tokens)},${csvCell(row.turns)}`)].join("\n"); mime = "text/csv"; }
  const blob = new Blob([body], { type: mime }); const url = URL.createObjectURL(blob); const anchor = document.createElement("a"); anchor.href = url; anchor.download = `codexpilot-usage-${analytics.range?.from || "report"}.${format === "md" ? "md" : format}`; anchor.click(); window.setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function csvCell(value: unknown) { const text = String(value ?? ""); return /^[=+\-@]/.test(text) ? `'${text.replace(/'/g, "''")}'` : `"${text.replace(/"/g, '""')}"`; }

function formatNumber(value: unknown) { const number = Number(value); return Number.isFinite(number) ? number.toLocaleString() : "—"; }
function formatCompact(value: unknown) { const number = Number(value); return Number.isFinite(number) ? new Intl.NumberFormat(undefined, { notation: "compact", maximumFractionDigits: 1 }).format(number) : "—"; }
function formatBytes(value: unknown) { const number = Number(value); if (!Number.isFinite(number)) return "Unavailable"; if (number < 1024 * 1024) return `${Math.round(number / 1024)} KB`; return `${(number / 1024 / 1024).toFixed(1)} MB`; }
function formatDuration(milliseconds: number) { const seconds = Math.max(0, Math.floor(milliseconds / 1000)); if (seconds < 60) return `${seconds}s`; const minutes = Math.floor(seconds / 60); if (minutes < 60) return `${minutes}m`; return `${Math.floor(minutes / 60)}h ${minutes % 60}m`; }
function formatRelative(seconds: number) { const elapsed = Math.max(0, Math.floor(Date.now() / 1000 - Number(seconds))); return elapsed < 60 ? "just now" : `${formatDuration(elapsed * 1000)} ago`; }

function ActivityScreen({ rows, onOpen }: { rows: SessionView[]; onOpen: (id: string) => void }) {
  return <section className="screen activity-screen"><NotificationInbox onOpen={onOpen} /><ApprovalInbox onOpen={onOpen} /><ActivityOverview rows={rows} onOpen={onOpen} /></section>;
}

type LocalNotice = { id: string; threadId: string; title: string; detail: string; createdAt: number; read: boolean };

function NotificationInbox({ onOpen }: { onOpen: (id: string) => void }) {
  const [notices, setNotices] = useState<LocalNotice[]>(() => {
    try { return JSON.parse(localStorage.getItem("codexpilot-inbox-v1") || "[]") as LocalNotice[]; } catch { return []; }
  });
  const seen = useRef<Record<string, string>>({});
  const load = useCallback(async () => {
    try {
      const data = await api<{ workspaces: Record<string, SessionRow[]> }>("/sessions");
      const current = Object.values(data.workspaces || {}).flatMap((entries) => entries);
      const nextSeen: Record<string, string> = {};
      const additions: LocalNotice[] = [];
      current.forEach((entry) => {
        const id = String(entry.thread.id); const status = statusFor(entry.thread); nextSeen[id] = status;
        if (seen.current[id] && seen.current[id] !== status) additions.push({ id: `${id}-${Date.now()}`, threadId: id, title: `${titleFor(entry.thread)} is ${statusLabel(status).toLowerCase()}`, detail: `${workspaceName(String(entry.thread.cwd || ""))} · ${statusDescription(status)}`, createdAt: Date.now(), read: false });
      });
      seen.current = nextSeen;
      if (additions.length) setNotices((items) => { const next = [...additions, ...items].slice(0, 30); localStorage.setItem("codexpilot-inbox-v1", JSON.stringify(next)); return next; });
    } catch { /* the session screen owns the visible connection error */ }
  }, []);
  useEffect(() => { void load(); const timer = window.setInterval(load, 8000); return () => window.clearInterval(timer); }, [load]);
  const unread = notices.filter((notice) => !notice.read).length;
  const markRead = (id: string) => setNotices((items) => { const next = items.map((notice) => notice.id === id ? { ...notice, read: true } : notice); localStorage.setItem("codexpilot-inbox-v1", JSON.stringify(next)); return next; });
  return <section className="notification-inbox"><div className="section-heading"><h2>Recent activity</h2><span className="inbox-count">{unread ? `${unread} new` : "Up to date"}</span></div>{notices.length ? <div className="notification-list">{notices.slice(0, 5).map((notice) => <button className={`notification-item ${notice.read ? "read" : ""}`} key={notice.id} onClick={() => { markRead(notice.id); onOpen(notice.threadId); }}><span className="notification-icon"><Bell size={15} /></span><span><strong>{notice.title}</strong><small>{notice.detail}</small></span><ChevronRight size={15} /></button>)}</div> : <p className="muted inbox-empty">Session changes will appear here while Pilot is open.</p>}</section>;
}

function ApprovalInbox({ onOpen }: { onOpen: (id: string) => void }) {
  const [approvals, setApprovals] = useState<ApprovalRequest[]>([]); const load = useCallback(async () => { try { const data = await api<{ approvals: ApprovalRequest[] }>("/approvals"); setApprovals(data.approvals || []); } catch { setApprovals([]); } }, []);
  useEffect(() => { void load(); const timer = window.setInterval(load, 5000); return () => window.clearInterval(timer); }, [load]);
  return <section className="approval-inbox"><div className="section-heading"><h2>Approval inbox</h2><span className="inbox-count">{approvals.length ? `${approvals.length} waiting` : "Clear"}</span></div>{approvals.length ? <div className="approval-inbox-list">{approvals.map((approval) => <button className="approval-inbox-item" key={String(approval.requestId)} onClick={() => onOpen(approval.threadId)}><span className="approval-inbox-icon"><ShieldCheck size={16} /></span><span><strong>{approval.respondable ? "Action available" : "Native client required"}</strong><small>{approval.command || approval.reason || approval.nativeMethod}</small><em>{approval.respondable ? "Owned by this Pilot connection · age unavailable" : "Display-only · answer in owning Codex client"}</em></span><ChevronRight size={16} /></button>)}</div> : <p className="muted inbox-empty">No native approvals are waiting.</p>}</section>;
}

function ActivityOverview({ rows, onOpen }: { rows: SessionView[]; onOpen: (id: string) => void }) {
  const attention = rows.filter((row) => ["approval", "error", "disconnected"].includes(statusFor(row.thread))); const inMotion = rows.filter((row) => statusFor(row.thread) === "running"); const recent = rows.slice().sort((a, b) => String(b.thread.updatedAt || b.thread.createdAt || "").localeCompare(String(a.thread.updatedAt || a.thread.createdAt || ""))).slice(0, 8);
  return <section className="screen activity-screen"><div className="screen-intro"><div className="intro-kicker"><ActivityIcon size={13} /> LIVE PULSE</div><h1>What’s happening.</h1><p>A simple view of the sessions that are moving, waiting, or need a second look.</p></div><div className="activity-summary"><div><span className="summary-number">{inMotion.length}</span><span>in motion</span></div><div><span className="summary-number">{attention.length}</span><span>need you</span></div><div><span className="summary-number">{rows.length}</span><span>total</span></div></div>{attention.length > 0 && <section className="activity-section"><SectionHeading title="Needs attention" /><div className="activity-list">{attention.map((row) => <ActivitySession key={String(row.thread.id)} row={row} onOpen={onOpen} />)}</div></section>}{inMotion.length > 0 && <section className="activity-section"><SectionHeading title="In motion" /><div className="activity-list">{inMotion.map((row) => <ActivitySession key={String(row.thread.id)} row={row} onOpen={onOpen} />)}</div></section>}<section className="activity-section"><SectionHeading title="Recent activity" /><div className="activity-list">{recent.length ? recent.map((row) => <ActivitySession key={String(row.thread.id)} row={row} onOpen={onOpen} />) : <EmptyState icon={<ActivityIcon size={23} />} title="Nothing to report" text="Your session activity will appear here." />}</div></section></section>;
}
function ActivitySession({ row, onOpen }: { row: SessionView; onOpen: (id: string) => void }) { const status = statusFor(row.thread); return <button className="activity-session" onClick={() => onOpen(String(row.thread.id))}><span className={`activity-session-icon ${status}`}><StatusDot status={status} /></span><span className="activity-session-copy"><strong>{titleFor(row.thread)}</strong><small>{workspaceName(row.cwd)} · {statusDescription(status)}</small></span><span className="activity-session-time">{latestActivity(row.thread)}</span><ChevronRight size={17} /></button>; }

function SettingsScreen({ theme, onTheme, paired, onRevoke }: { theme: "dark" | "light"; onTheme: (theme: "dark" | "light") => void; paired: boolean; onRevoke: () => void }) {
  const standalone = window.matchMedia?.("(display-mode: standalone)").matches || (window.navigator as Navigator & { standalone?: boolean }).standalone;
  return <section className="screen settings-screen"><div className="screen-intro"><div className="intro-kicker"><Settings size={13} /> YOUR PILOT</div><h1>Make it yours.</h1><p>A few quiet settings for a calmer way to work.</p></div><div className="settings-group"><p className="settings-label">APPEARANCE</p><div className="setting-card theme-setting"><div className="setting-leading"><span className="setting-icon"><Moon size={17} /></span><span><strong>Theme</strong><small>Choose how Pilot looks on this device.</small></span></div><div className="theme-toggle"><button className={theme === "dark" ? "selected" : ""} onClick={() => onTheme("dark")}><Moon size={14} /> Dark</button><button className={theme === "light" ? "selected" : ""} onClick={() => onTheme("light")}><Sun size={14} /> Light</button></div></div></div><div className="settings-group"><p className="settings-label">CONNECTION</p><div className="setting-card"><div className="setting-leading"><span className="setting-icon success"><Wifi size={17} /></span><span><strong>Private workstation</strong><small>{paired ? "Connected and paired" : "Pairing required"}</small></span></div><span className="setting-value success-text">{paired ? "Secure" : "Offline"}</span></div><div className="setting-card"><div className="setting-leading"><span className="setting-icon"><ShieldCheck size={17} /></span><span><strong>Native Codex controls</strong><small>Approvals and sandbox policy stay with Codex.</small></span></div><span className="setting-value">Protected</span></div></div><div className="settings-group"><p className="settings-label">ON YOUR IPHONE</p><div className="install-card"><span className="install-icon"><Sparkles size={18} /></span><div><strong>{standalone ? "Pilot is on your Home Screen" : "Make Pilot feel at home"}</strong><p>{standalone ? "You are using the installed app experience." : "In Safari, tap Share, then Add to Home Screen for a focused full-screen experience."}</p></div></div></div><div className="settings-group danger-group"><p className="settings-label">DEVICE ACCESS</p><div className="setting-card danger-card"><div className="setting-leading"><span className="setting-icon danger"><WifiOff size={17} /></span><span><strong>Revoke this device</strong><small>Ends this device’s access. Pairing again requires a new local code.</small></span></div><button className="danger-button" onClick={onRevoke}>Revoke</button></div></div><p className="settings-footer">CodexPilot · private, local, and built for your workflow.</p></section>;
}

function SessionFacts({ thread }: { thread: Json }) { const model = thread.model || thread.modelName || thread.modelProvider; const reasoning = thread.reasoningEffort || thread.reasoning?.effort; const usage = thread.tokenUsage || thread.usage; const tokens = usage && (usage.totalTokens ?? usage.total ?? (usage.inputTokens || usage.outputTokens)); const facts = [model && `Model ${model}`, reasoning && `Reasoning ${reasoning}`, tokens && `${tokens.toLocaleString?.() || tokens} tokens`].filter(Boolean); return facts.length ? <div className="session-facts">{facts.map((fact) => <span key={String(fact)}>{fact}</span>)}</div> : null; }

function threadTokenUsage(thread: Json): Json | null {
  const usage = thread.tokenUsage || thread.usage;
  return usage && typeof usage === "object" ? usage as Json : null;
}

function ContextMeter({ thread, usage }: { thread: Json; usage: Json | null }) {
  const model = String(thread.model || thread.modelName || "Native model");
  const contextWindow = Number(usage?.modelContextWindow || thread.contextWindow || thread.modelContextWindow || 0);
  const contextUsed = Number(thread.contextUsage?.usedTokens ?? thread.contextUsage?.tokens ?? thread.context?.usedTokens ?? 0);
  const lastTurn = Number(usage?.last?.totalTokens || 0);
  const percent = contextWindow > 0 && contextUsed >= 0 ? Math.min(100, Math.max(0, contextUsed / contextWindow * 100)) : null;
  return <div className="context-meter" aria-label="Context usage"><div className="context-meter-copy"><span><Gauge size={13} /> Context</span><small>{model}{lastTurn ? ` · last turn ${formatCompact(lastTurn)}` : ""}</small></div>{percent === null ? <span className="context-meter-unavailable">Native context usage unavailable</span> : <><div className="context-meter-track"><span style={{ width: `${percent}%` }} /></div><strong>{Math.round(percent)}%</strong></>}</div>;
}

function Conversation({ session, commands, onBack, onToast, onRefresh }: { session: SessionView; commands: NativeCommand[]; onBack: () => void; onToast: (message: string) => void; onRefresh: () => void }) {
  const [history, setHistory] = useState<any[]>([]); const [loading, setLoading] = useState(true); const [error, setError] = useState(""); const [live, setLive] = useState<StatusKind>(); const [activeTurn, setActiveTurn] = useState(""); const [stream, setStream] = useState(""); const [tokenUsage, setTokenUsage] = useState<Json | null>(threadTokenUsage(session.thread)); const [activities, setActivities] = useState<Json[]>([]); const [approvals, setApprovals] = useState<ApprovalRequest[]>([]); const [composer, setComposer] = useState(""); const [attachments, setAttachments] = useState<DraftAttachment[]>([]); const [sending, setSending] = useState(false); const [resuming, setResuming] = useState(false); const [approvalBusy, setApprovalBusy] = useState(""); const [showJump, setShowJump] = useState(false); const [paletteOpen, setPaletteOpen] = useState(false); const [commandQuery, setCommandQuery] = useState(""); const [action, setAction] = useState<NativeCommand | null>(null);
  const endRef = useRef<HTMLDivElement>(null); const fileInputRef = useRef<HTMLInputElement>(null); const attachmentsRef = useRef<DraftAttachment[]>([]); const shouldStick = useRef(true); const thread = session.thread; const threadId = String(thread.id); const messages = useMemo(() => historyMessages(history), [history]); const state = statusFor(thread, live); attachmentsRef.current = attachments;
  useEffect(() => {
    const root = document.documentElement;
    const viewport = window.visualViewport;
    const updateViewport = () => {
      const height = viewport?.height || window.innerHeight;
      const keyboardOpen = Boolean(viewport && window.innerHeight - viewport.height > 120);
      root.style.setProperty("--codexpilot-viewport-height", `${Math.round(height)}px`);
      root.classList.toggle("codexpilot-keyboard-open", keyboardOpen);
    };
    updateViewport();
    window.addEventListener("resize", updateViewport, { passive: true });
    viewport?.addEventListener("resize", updateViewport, { passive: true });
    viewport?.addEventListener("scroll", updateViewport, { passive: true });
    return () => {
      window.removeEventListener("resize", updateViewport);
      viewport?.removeEventListener("resize", updateViewport);
      viewport?.removeEventListener("scroll", updateViewport);
      root.classList.remove("codexpilot-keyboard-open");
      root.style.removeProperty("--codexpilot-viewport-height");
    };
  }, []);
  const load = useCallback(async () => { setLoading(true); try { const data = await api<any[]>(`/sessions/${encodeURIComponent(threadId)}/history`); setHistory(data); setError(""); } catch (caught) { setError(caught instanceof Error ? caught.message : "History unavailable"); } finally { setLoading(false); } }, [threadId]);
  const loadApprovals = useCallback(async () => { if (!session.loadedOnDaemon) { setApprovals([]); return; } try { const data = await api<{ approvals: ApprovalRequest[] }>(`/sessions/${encodeURIComponent(threadId)}/approvals`); setApprovals(data.approvals || []); } catch { setApprovals([]); } }, [session.loadedOnDaemon, threadId]);
  useEffect(() => { setLive(undefined); setActiveTurn(""); setStream(""); setTokenUsage(threadTokenUsage(session.thread)); setActivities([]); setApprovals([]); shouldStick.current = true; void load(); void loadApprovals(); }, [load, loadApprovals, session.thread]);
  useEffect(() => () => attachmentsRef.current.forEach((attachment) => URL.revokeObjectURL(attachment.url)), []);
  useEffect(() => { const saved = localStorage.getItem(`codexpilot-draft-${threadId}`); if (saved) setComposer(saved); }, [threadId]);
  useEffect(() => { if (composer) localStorage.setItem(`codexpilot-draft-${threadId}`, composer); else localStorage.removeItem(`codexpilot-draft-${threadId}`); }, [composer, threadId]);
  useEffect(() => { if (fileInputRef.current) fileInputRef.current.accept = "image/jpeg,image/png,image/gif,image/webp,text/plain,text/markdown,text/csv,application/json"; }, []);
  useEffect(() => {
    if (!session.loadedOnDaemon) return;
    let closed = false; let retryTimer: number | undefined; let delay = 500; let socket: WebSocket | undefined;
    const connect = () => { if (closed) return; socket = new WebSocket(`${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/api/events/${encodeURIComponent(threadId)}`); socket.onopen = () => { delay = 500; if (live === "disconnected") setLive(undefined); void load(); void loadApprovals(); }; socket.onmessage = (message) => { try { const event = JSON.parse(message.data) as Json; const method = String(event.method || ""); if (method === "pilot/disconnected") { setLive("disconnected"); return; } if (method === "pilot/event-gap") { setActivities((items) => [...items.slice(-4), event]); void load(); return; } if (method === "thread/tokenUsage/updated" && event.params?.threadId === threadId) { setTokenUsage(event.params.tokenUsage || null); return; } if (method === "pilot/approval/request" && event.params?.threadId === threadId) { const request = event.params as ApprovalRequest; setApprovals((items) => items.some((item) => String(item.requestId) === String(request.requestId)) ? items : [...items, request]); setLive("approval"); return; } if (method === "turn/started") { const id = event.params?.turn?.id || event.params?.turnId; if (id) setActiveTurn(id); setLive("running"); return; } if (method === "turn/completed" || method === "turn/failed" || method === "turn/interrupted") { setLive(method === "turn/failed" ? "error" : "idle"); setActiveTurn(""); setStream(""); void load(); void loadApprovals(); return; } if (method.includes("status") || method === "thread/status/changed") { const type = event.params?.status?.type || event.params?.thread?.status?.type; if (type === "idle") setLive("idle"); else if (type === "active" || type === "running") setLive("running"); else if (type === "systemError") setLive("error"); return; } const text = eventText(event); if (text && (method.includes("delta") || method.includes("message"))) { setStream((value) => value + text); setLive("running"); } if (method.includes("execution") || method.includes("file") || method.includes("tool")) setActivities((items) => [...items.slice(-4), event]); } catch { setError("A live event could not be read. Refresh to reconcile history."); } }; socket.onerror = () => setLive("disconnected"); socket.onclose = () => { if (!closed) { setLive("disconnected"); retryTimer = window.setTimeout(connect, delay); delay = Math.min(delay * 2, 15000); } }; };
    connect(); const onVisible = () => { if (document.visibilityState === "visible" && (!socket || socket.readyState !== WebSocket.OPEN)) { if (retryTimer) window.clearTimeout(retryTimer); connect(); } }; document.addEventListener("visibilitychange", onVisible); return () => { closed = true; document.removeEventListener("visibilitychange", onVisible); if (retryTimer) window.clearTimeout(retryTimer); socket?.close(); };
  }, [session.loadedOnDaemon, threadId, load, loadApprovals]);
  useEffect(() => { if (shouldStick.current) endRef.current?.scrollIntoView({ behavior: "smooth" }); }, [messages.length, stream, activities.length]);
  const selectFiles = (event: React.ChangeEvent<HTMLInputElement>) => { const chosen = Array.from(event.target.files || []); if (chosen.length + attachments.length > 3) { setError("Choose at most three attachments per turn."); return; } const imageTypes = ["image/jpeg", "image/png", "image/gif", "image/webp"]; const textTypes = ["text/plain", "text/markdown", "text/csv", "application/json"]; const accepted = chosen.filter((file) => (imageTypes.includes(file.type) && file.size <= 6 * 1024 * 1024) || (textTypes.includes(file.type) && file.size <= 512 * 1024)); if (accepted.length !== chosen.length) setError("Supported files are JPEG, PNG, GIF, WebP up to 6 MiB, or UTF-8 text/JSON/Markdown/CSV up to 512 KiB."); setAttachments((items) => [...items, ...accepted.map((file) => ({ file, url: imageTypes.includes(file.type) ? URL.createObjectURL(file) : "" }))]); event.target.value = ""; };
  const removeAttachment = (index: number) => { const attachment = attachments[index]; if (attachment) URL.revokeObjectURL(attachment.url); setAttachments((items) => items.filter((_, itemIndex) => itemIndex !== index)); };
  const toDataUrl = (file: File) => new Promise<string>((resolve, reject) => { const reader = new FileReader(); reader.onload = () => resolve(String(reader.result)); reader.onerror = () => reject(new Error("Could not read image")); reader.readAsDataURL(file); });
  const submit = async (event: FormEvent) => { event.preventDefault(); const text = composer.trim(); if ((!text && !attachments.length) || sending || paletteOpen) return; setSending(true); setError(""); try { if (state === "running" || state === "approval") { if (attachments.length) throw new Error("Images can only be added to a new turn"); if (!activeTurn) throw new Error("No exact active turn is available yet"); await api(`/sessions/${encodeURIComponent(threadId)}/turns/${encodeURIComponent(activeTurn)}/steer`, { method: "POST", body: JSON.stringify({ text }) }); } else { const imageInputs = await Promise.all(attachments.map(async ({ file }) => ({ name: file.name, mediaType: file.type, data: await toDataUrl(file) }))); const result = await api<Json>(`/sessions/${encodeURIComponent(threadId)}/turns`, { method: "POST", body: JSON.stringify({ text, attachments: imageInputs }) }); setActiveTurn(result.turn?.id || ""); setLive("running"); attachments.forEach((attachment) => URL.revokeObjectURL(attachment.url)); setAttachments([]); } setComposer(""); shouldStick.current = true; } catch (caught) { setError(caught instanceof Error ? caught.message : "Task was refused"); } finally { setSending(false); } };
  const stop = async () => { if (!activeTurn) return; setSending(true); try { await api(`/sessions/${encodeURIComponent(threadId)}/turns/${encodeURIComponent(activeTurn)}/interrupt`, { method: "POST" }); onToast("Interrupt requested for this turn."); } catch (caught) { setError(caught instanceof Error ? caught.message : "Interrupt was refused"); } finally { setSending(false); } };
  const resume = async () => { setResuming(true); setError(""); try { await api(`/sessions/${encodeURIComponent(threadId)}/resume`, { method: "POST" }); onToast("Exact stored session resumed."); onRefresh(); } catch (caught) { setError(caught instanceof Error ? caught.message : "Resume was refused; no new session was created."); } finally { setResuming(false); } };
  const answerApproval = async (approval: ApprovalRequest, decision: string) => { setApprovalBusy(String(approval.requestId)); setError(""); try { await api(`/sessions/${encodeURIComponent(threadId)}/approvals/respond`, { method: "POST", body: JSON.stringify({ requestId: approval.requestId, turnId: approval.turnId, decision }) }); setApprovals((items) => items.filter((item) => String(item.requestId) !== String(approval.requestId))); onToast(`Native approval ${decision}.`); } catch (caught) { setError(caught instanceof Error ? caught.message : "Approval was not answered; reconcile in Codex."); void loadApprovals(); } finally { setApprovalBusy(""); } };
  return <section className="conversation-screen">
    <div className="conversation-header">
      <button className="back-button" onClick={onBack}><ArrowLeft size={18} /><span>Back</span></button>
      <div className="conversation-title"><span>{titleFor(thread)}</span><small>{workspaceName(session.cwd)}{!session.loadedOnDaemon ? " · History" : ""}</small></div>
      <div className="conversation-actions"><QuickFind compact /><StatusChip status={state} /><button className="icon-button" aria-label="More conversation options" onClick={() => { setPaletteOpen(true); setCommandQuery(""); }}><MoreHorizontal size={19} /></button></div>
    </div>
    <div className="conversation-body">
      <div className="conversation-context">
        <div className="context-line"><span className="context-workspace"><Folder size={14} /> {workspaceName(session.cwd)}</span><span className="context-separator">/</span><span>{session.loadedOnDaemon ? "Live session" : "Stored history"}</span></div>
        <details className="session-details">
          <summary><ChevronDown size={14} /> Session details</summary>
          <div className="session-details-grid"><span><small>Workspace</small><code title={session.cwd}>{session.cwd}</code></span><SessionFacts thread={thread} /></div>
        </details>
      </div>
      {error && <ErrorBanner message={error} onRetry={load} />}
      {approvals.map((approval) => <ApprovalCard key={String(approval.requestId)} approval={approval} busy={approvalBusy === String(approval.requestId)} onAnswer={(decision) => void answerApproval(approval, decision)} />)}
      <div className="message-region">
        <div className="message-scroll" onScroll={(event) => { const node = event.currentTarget; const nearBottom = node.scrollHeight - node.scrollTop - node.clientHeight < 100; shouldStick.current = nearBottom; setShowJump(!nearBottom); }}>
          {loading ? <div className="loading-card"><span className="loading-orb"><LoaderCircle className="spin" size={19} /></span><span>Loading conversation…</span></div> : messages.length ? messages.map((message) => <MessageBubble key={message.id} message={message} onToast={onToast} />) : <div className="conversation-empty"><div className="empty-orbit small"><Sparkles size={21} /></div><h2>A fresh page</h2><p className="muted">Send a task when you’re ready. Native approvals are shown here only when this connection owns them.</p></div>}
          {stream && <MessageBubble message={{ id: "live", role: "assistant", text: stream }} live onToast={onToast} />}
          {activities.length > 0 && <div className="activity-stack">{activities.map((item, index) => <ActivityEvent key={`${item.method}-${index}`} event={item} />)}</div>}
          <div ref={endRef} />
        </div>
        {showJump && <button className="jump-button" onClick={() => { shouldStick.current = true; setShowJump(false); endRef.current?.scrollIntoView({ behavior: "smooth" }); }}><ChevronDown size={16} /> Latest</button>}
      </div>
      {session.loadedOnDaemon && <ContextMeter thread={thread} usage={tokenUsage} />}
      {!session.loadedOnDaemon ? <div className="locked-composer"><Archive size={17} /><span><strong>Stored history</strong> Read-only until you explicitly resume this exact session.</span><button className="primary-button" onClick={() => void resume()} disabled={resuming}>{resuming ? <LoaderCircle className="spin" size={16} /> : <Zap size={16} />} Resume exact session</button></div> : <form className="composer-wrap" onSubmit={submit}>{paletteOpen && <CommandPalette commands={commands.filter((command) => command.availableDuringTask || state !== "running")} query={commandQuery} onQuery={(value) => { setCommandQuery(value); setComposer(value ? `/${value}` : "/"); }} onSelect={(command) => { setPaletteOpen(false); setCommandQuery(""); setComposer(""); setAction(command); }} onClose={() => { setPaletteOpen(false); setCommandQuery(""); }} />}<div className="attachment-chips">{attachments.map((attachment, index) => <span className="attachment-chip" key={`${attachment.file.name}-${index}`}><img src={attachment.url} alt="" /><span>{attachment.file.name}</span><button type="button" onClick={() => removeAttachment(index)} aria-label={`Remove ${attachment.file.name}`}><X size={13} /></button></span>)}</div><input ref={fileInputRef} type="file" accept="image/jpeg,image/png,image/gif,image/webp" multiple hidden onChange={selectFiles} /><div className="composer"><textarea value={composer} onChange={(event) => { const value = event.target.value; setComposer(value); const commandMode = value.startsWith("/") && !value.includes(" "); setPaletteOpen(commandMode); setCommandQuery(commandMode ? value.slice(1) : ""); }} onFocus={(event) => window.setTimeout(() => event.currentTarget.scrollIntoView({ block: "nearest", inline: "nearest" }), 50)} placeholder={state === "running" ? "Steer the active turn…" : "Ask Codex anything…"} rows={1} onKeyDown={(event) => { if (event.key === "Escape") { setPaletteOpen(false); return; } if (event.key === "Enter" && !event.shiftKey) { event.preventDefault(); void submit(event); } }} /><div className="composer-foot"><button type="button" className="command-button" onClick={() => fileInputRef.current?.click()} disabled={state === "running" || state === "approval" || sending}><Paperclip size={14} /> Attach</button><button type="button" className="command-button" onClick={() => { setPaletteOpen((value) => !value); setCommandQuery(""); setComposer("/"); }}><CommandIcon size={14} /> Commands</button><div>{state === "running" || state === "approval" ? <button type="button" className="stop-button" onClick={stop} disabled={!activeTurn || sending}><Square size={12} fill="currentColor" /> Interrupt</button> : <span className="composer-hint">Enter to send · Shift + Enter for a new line</span>}<button className="send-button" type="submit" disabled={(!composer.trim() && !attachments.length) || sending || state === "approval" || paletteOpen}>{sending ? <LoaderCircle className="spin" size={17} /> : <Send size={17} />}</button></div></div></div></form>}<div className="chat-footnote"><span><ShieldCheck size={14} /> Native policy unchanged · uncertain writes are never retried</span><button onClick={onRefresh}><RefreshCw size={13} /> Refresh</button></div>
    </div>
    {action && <ActionRouter command={action} session={session} onClose={() => setAction(null)} onToast={onToast} onRefresh={onRefresh} />}
  </section>;
}

function ApprovalCard({ approval, busy, onAnswer }: { approval: ApprovalRequest; busy: boolean; onAnswer: (decision: string) => void }) {
  const decisions = (approval.availableDecisions || []).filter((decision) => ["accept", "decline", "cancel"].includes(decision));
  return <article className="approval-card"><div className="approval-head"><span className="approval-icon"><ShieldCheck size={17} /></span><div><strong>{approval.respondable ? "Codex is waiting for you" : "Permission request"}</strong><small>{approval.nativeMethod}</small></div><span className="approval-badge">Exact turn</span></div><div className="approval-details">{approval.command && <code>{approval.command}</code>}<p>{approval.reason || "Native Codex requested an explicit decision."}</p>{approval.cwd && <small>Workspace: {approval.cwd}</small>}{approval.grantRoot && <small>Grant root: {approval.grantRoot}</small>}</div>{approval.respondable ? <div className="approval-actions">{decisions.length ? decisions.map((decision) => <button key={decision} className={decision === "accept" ? "primary-button" : "secondary-button"} disabled={busy} onClick={() => onAnswer(decision)}>{busy ? <LoaderCircle className="spin" size={15} /> : decision === "accept" ? <Check size={15} /> : <X size={15} />} {decision === "accept" ? "Approve once" : decision === "decline" ? "Decline" : "Cancel"}</button>) : <small className="muted">No safe native choice was offered.</small>}</div> : <p className="approval-closed"><LockKeyholeIcon /> Answer this permission request in its owning Codex client.</p>}</article>;
}

function LockKeyholeIcon() { return <ShieldCheck size={14} />; }

function ActionRouter({ command, session, onClose, onToast, onRefresh }: { command: NativeCommand; session: SessionView; onClose: () => void; onToast: (message: string) => void; onRefresh: () => void }) {
  if (command.name === "mention") return <MentionPanel session={session} onClose={onClose} onToast={onToast} />;
  if (command.name === "queue") return <QueuePanel session={session} onClose={onClose} onToast={onToast} onRefresh={onRefresh} />;
  if (["diff", "pwd", "resume", "approve", "copy", "theme", "clear", "stop"].includes(command.name)) return <FeatureActionPanel command={command} session={session} onClose={onClose} onToast={onToast} />;
  return <NativeActionPanel command={command} session={session} onClose={onClose} onToast={onToast} onRefresh={onRefresh} />;
}

type QueueItem = { id: string; text: string; state: "queued" | "failed" };

function QueuePanel({ session, onClose, onToast, onRefresh }: { session: SessionView; onClose: () => void; onToast: (message: string) => void; onRefresh: () => void }) {
  const threadId = String(session.thread.id); const key = `codexpilot-queue-v1-${threadId}`;
  const [items, setItems] = useState<QueueItem[]>(() => { try { const stored = JSON.parse(localStorage.getItem(key) || "[]"); return Array.isArray(stored) ? stored.filter((item) => item && typeof item.id === "string" && typeof item.text === "string") : []; } catch { return []; } });
  const [draft, setDraft] = useState(""); const [busy, setBusy] = useState(""); const [error, setError] = useState("");
  useEffect(() => { localStorage.setItem(key, JSON.stringify(items)); }, [items, key]);
  const add = () => { const text = draft.trim(); if (!text || text.length > 65536) return; setItems((current) => [...current, { id: crypto.randomUUID(), text, state: "queued" }]); setDraft(""); };
  const execute = async (item: QueueItem) => { if (!session.loadedOnDaemon || statusFor(session.thread) !== "idle") { setError("Queue execution is paused until this exact session is loaded and idle."); return; } setBusy(item.id); setError(""); try { await api(`/sessions/${encodeURIComponent(threadId)}/turns`, { method: "POST", body: JSON.stringify({ text: item.text }) }); setItems((current) => current.filter((queued) => queued.id !== item.id)); onToast("Queued task started once, with no automatic retry."); onRefresh(); } catch (caught) { setItems((current) => current.map((queued) => queued.id === item.id ? { ...queued, state: "failed" } : queued)); setError(caught instanceof Error ? caught.message : "Queued task was refused; it was not retried."); } finally { setBusy(""); } };
  const move = (index: number, direction: -1 | 1) => setItems((current) => { const next = [...current]; const target = index + direction; if (target < 0 || target >= next.length) return current; [next[index], next[target]] = [next[target], next[index]]; return next; });
  const edit = (item: QueueItem) => { const text = window.prompt("Edit queued task", item.text); if (text?.trim() && text.length <= 65536) setItems((current) => current.map((queued) => queued.id === item.id ? { ...queued, text: text.trim(), state: "queued" } : queued)); };
  return <div className="modal-backdrop" role="presentation" onMouseDown={(event) => { if (event.currentTarget === event.target) onClose(); }}><div className="native-panel" role="dialog" aria-modal="true" aria-labelledby="queue-panel-title"><div className="native-panel-head"><div><p className="eyebrow">LOCAL PRODUCTIVITY</p><h2 id="queue-panel-title">Task queue</h2><p className="muted">Manual only. One task starts at a time, and uncertainty stops the queue.</p></div><button className="icon-button" onClick={onClose} aria-label="Close"><X size={18} /></button></div>{error && <p className="form-error"><CircleAlert size={15} /> {error}</p>}<div className="queue-add"><textarea value={draft} onChange={(event) => setDraft(event.target.value)} placeholder="Add a task to this session…" rows={3} /><button className="primary-button" disabled={!draft.trim()} onClick={add}><Plus size={15} /> Add to queue</button></div><div className="queue-list">{items.length ? items.map((item, index) => <article className="queue-item" key={item.id}><div><strong>{item.state === "failed" ? "Needs review" : `Queued ${index + 1}`}</strong><p>{item.text}</p></div><div className="queue-item-actions"><button className="icon-button" onClick={() => move(index, -1)} disabled={index === 0} aria-label="Move task up"><ChevronDown size={15} className="rotate-up" /></button><button className="icon-button" onClick={() => move(index, 1)} disabled={index === items.length - 1} aria-label="Move task down"><ChevronDown size={15} /></button><button className="icon-button" onClick={() => edit(item)} disabled={Boolean(busy)} aria-label="Edit queued task">✎</button><button className="secondary-button" onClick={() => void execute(item)} disabled={Boolean(busy) || index !== 0}>{busy === item.id ? <LoaderCircle className="spin" size={14} /> : <Send size={14} />} Run once</button><button className="icon-button" onClick={() => setItems((current) => current.filter((queued) => queued.id !== item.id))} aria-label="Remove queued task"><X size={15} /></button></div></article>) : <p className="muted queue-empty">Nothing queued for this session.</p>}</div><div className="native-panel-foot"><span><ShieldCheck size={14} /> Stored locally without credentials</span><button className="secondary-button" onClick={() => { if (window.confirm("Clear this session queue?")) setItems([]); }}>Clear queue</button></div></div></div>;
}

function MentionPanel({ session, onClose, onToast }: { session: SessionView; onClose: () => void; onToast: (message: string) => void }) {
  const [path, setPath] = useState("."); const [entries, setEntries] = useState<Json[]>([]); const [error, setError] = useState(""); const [busy, setBusy] = useState(false);
  const load = useCallback(async (nextPath: string) => { setBusy(true); setError(""); try { const data = await api<Json>(`/sessions/${encodeURIComponent(String(session.thread.id))}/files?path=${encodeURIComponent(nextPath)}`); setPath(nextPath); setEntries(Array.isArray(data.entries) ? data.entries : []); } catch (caught) { setError(caught instanceof Error ? caught.message : "Workspace files are unavailable"); } finally { setBusy(false); } }, [session.thread.id]);
  useEffect(() => { void load("."); }, [load]);
  const reference = (name: string) => { const value = path === "." ? name : `${path}/${name}`; void navigator.clipboard?.writeText(`@${value}`); onToast(`Copied @${value} to the composer clipboard.`); };
  const parent = path === "." ? "." : path.split("/").slice(0, -1).join("/") || ".";
  return <div className="modal-backdrop" role="presentation" onMouseDown={(event) => { if (event.currentTarget === event.target) onClose(); }}><div className="native-panel" role="dialog" aria-modal="true" aria-labelledby="mention-panel-title"><div className="native-panel-head"><div><p className="eyebrow">SAFE WORKSPACE BROWSER</p><h2 id="mention-panel-title">Mention a file</h2><p className="muted">Only the exact native workspace is visible. Sensitive names and symlinks are blocked.</p></div><button className="icon-button" onClick={onClose} aria-label="Close"><X size={18} /></button></div>{error && <p className="form-error"><CircleAlert size={15} /> {error}</p>}<div className="native-readout"><p><code>{path}</code></p>{path !== "." && <button className="secondary-button" onClick={() => void load(parent)}>Up one level</button>}{busy ? <LoaderCircle className="spin" size={18} /> : entries.map((entry) => { const name = String(entry.name || entry.path || ""); const directory = Boolean(entry.isDirectory || entry.kind === "directory" || entry.type === "directory"); return <button className="native-choice" key={name} onClick={() => directory ? void load(path === "." ? name : `${path}/${name}`) : reference(name)}><span><strong>{directory ? "Folder" : "File"} · {name}</strong><small>{directory ? "Open folder" : "Copy an explicit @ reference"}</small></span><ChevronRight size={15} /></button>; })}</div><div className="native-panel-foot"><span><ShieldCheck size={14} /> No arbitrary paths or file writes</span><button className="secondary-button" onClick={onClose}>Close</button></div></div></div>;
}

function FeatureActionPanel({ command, session, onClose, onToast }: { command: NativeCommand; session: SessionView; onClose: () => void; onToast: (message: string) => void }) {
  const [data, setData] = useState<Json | null>(null); const [error, setError] = useState("");
  useEffect(() => { if (command.name !== "diff") return; api<Json>(`/sessions/${encodeURIComponent(String(session.thread.id))}/changes`).then(setData).catch((caught) => setError(caught instanceof Error ? caught.message : "Workspace changes are unavailable")); }, [command.name, session.thread.id]);
  const title = command.name === "diff" ? "Workspace changes" : `/${command.name}`;
  return <div className="modal-backdrop" role="presentation" onMouseDown={(event) => { if (event.currentTarget === event.target) onClose(); }}><div className="native-panel" role="dialog" aria-modal="true" aria-labelledby="feature-panel-title"><div className="native-panel-head"><div><p className="eyebrow">CODEXPILOT · VERIFIED SURFACE</p><h2 id="feature-panel-title">{title}</h2><p className="muted">{command.description}</p></div><button className="icon-button" onClick={onClose} aria-label="Close"><X size={18} /></button></div>{error && <p className="form-error"><CircleAlert size={15} /> {error}</p>}{command.name === "diff" && <div className="native-readout"><p>Read-only Git inspection bound to the exact native workspace.</p>{data && <><pre>{String(data.status || "No status output")}</pre><details><summary>Show diff</summary><pre>{String(data.diff || "No unstaged diff")}</pre></details></>}</div>}{command.name === "pwd" && <div className="native-action-copy"><p>This session workspace is:</p><code>{session.cwd}</code></div>}{command.name === "resume" && <div className="native-action-copy"><p>Resume is explicit and exact-thread only. Open a stored session from Workspaces to run native <code>thread/resume</code>; no new turn starts automatically.</p></div>}{command.name === "approve" && <div className="native-action-copy"><p>Approval cards appear inline when this authenticated connection owns the native request. Permission requests and approvals owned by another client remain display-only.</p></div>}{command.name === "copy" && <div className="native-action-copy"><p>Use the copy button on any assistant message. This command never sends text to Codex.</p></div>}{command.name === "theme" && <div className="native-action-copy"><p>Theme is controlled from Settings and stored only as a local visual preference.</p></div>}{command.name === "clear" && <div className="native-action-copy"><p>The composer is already clear. Close this panel to continue.</p></div>}{command.name === "stop" && <div className="native-action-copy"><p>Use Interrupt in the composer to stop the exact active turn. Pilot refuses stale turn identities.</p></div>}<div className="native-panel-foot"><span><ShieldCheck size={14} /> No automatic approval or mutation retry</span><button className="secondary-button" onClick={() => { onToast(`${command.name} is scoped to this client.`); onClose(); }}>Close</button></div></div></div>;
}

function ModelPicker({ models, selectedModel, selectedEffort, onModel, onEffort }: { models: NativeModel[]; selectedModel: string; selectedEffort: string; onModel: (model: NativeModel) => void; onEffort: (effort: string) => void }) {
  const [query, setQuery] = useState("");
  const selected = modelForSelection(models, selectedModel);
  const filtered = models.filter((model) => `${model.displayName} ${model.model} ${model.description}`.toLowerCase().includes(query.trim().toLowerCase()));
  return <div className="model-picker">
    <div className="model-summary"><span><strong>{selected?.displayName || "Choose a model"}</strong><small>{selected?.model || "Select from the native catalog"}</small></span>{selected?.isDefault && <em>Native default model</em>}</div>
    <label className="model-search"><Search size={15} /><input value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Search models" aria-label="Search models" /></label>
    <div className="model-list" role="radiogroup" aria-label="Available models">{filtered.length ? filtered.map((model) => <button type="button" key={model.id} className={`model-option ${selected?.id === model.id ? "selected" : ""}`} onClick={() => onModel(model)} role="radio" aria-checked={selected?.id === model.id}><span className="model-option-copy"><strong>{model.displayName}</strong><small>{model.description || model.model}</small></span>{selected?.id === model.id && <Check size={16} />}</button>) : <p className="muted">No native models match this search.</p>}</div>
    {selected && <fieldset className="reasoning-group"><legend>Reasoning effort <small>Native default: {readableEffortLabel(selected.defaultReasoningEffort)}</small></legend><div className="reasoning-options" role="radiogroup" aria-label="Reasoning effort"><button type="button" className={`reasoning-option ${selectedEffort === "" ? "selected" : ""}`} onClick={() => onEffort("")} role="radio" aria-checked={selectedEffort === ""}><strong>Native default</strong><small>{readableEffortLabel(selected.defaultReasoningEffort)}</small></button>{selected.supportedReasoningEfforts.map((effort) => <button type="button" key={effort.reasoningEffort} className={`reasoning-option ${selectedEffort === effort.reasoningEffort ? "selected" : ""}`} onClick={() => onEffort(effort.reasoningEffort)} role="radio" aria-checked={selectedEffort === effort.reasoningEffort}><strong>{readableEffortLabel(effort.reasoningEffort)}</strong><small>{effort.description || "Native model option"}</small></button>)}</div></fieldset>}
  </div>;
}

function NativeActionPanel({ command, session, onClose, onToast, onRefresh }: { command: NativeCommand; session: SessionView; onClose: () => void; onToast: (message: string) => void; onRefresh: () => void }) {
  const threadId = String(session.thread.id); const [data, setData] = useState<Json | null>(null); const [busy, setBusy] = useState(false); const [error, setError] = useState(""); const [selectedModel, setSelectedModel] = useState(String(session.thread.model || session.thread.modelName || "")); const [selectedEffort, setSelectedEffort] = useState(String(session.thread.reasoningEffort || session.thread.reasoning?.effort || ""));
  useEffect(() => { let path = ""; if (command.name === "model") path = "/models"; else if (command.name === "usage") path = `/usage?thread=${encodeURIComponent(threadId)}`; else if (command.name === "skills") path = `/skills?thread=${encodeURIComponent(threadId)}`; else if (command.name === "mcp") path = `/mcp?thread=${encodeURIComponent(threadId)}`; else if (command.name === "goal") path = `/sessions/${encodeURIComponent(threadId)}/goal`; else if (command.name === "diff") path = `/sessions/${encodeURIComponent(threadId)}/changes`; if (!path) return; api<Json>(path).then(setData).catch((caught) => setError(caught instanceof Error ? caught.message : "Native data is unavailable")); }, [command.name, threadId]);
  const models = useMemo(() => normalizeModelCatalog(data), [data]);
  useEffect(() => { if (command.name !== "model" || !models.length) return; const next = defaultModel(models, selectedModel); if (next && next.model !== selectedModel) setSelectedModel(next.model); if (next && !effortIsSupported(next, selectedEffort)) setSelectedEffort(""); }, [command.name, models, selectedEffort, selectedModel]);
  const selected = modelForSelection(models, selectedModel);
  const run = async (path: string, body?: Json, method = "POST") => { setBusy(true); setError(""); try { const result = await api<Json>(path, { method, ...(body ? { body: JSON.stringify(body) } : {}) }); onToast(`${command.name} completed through native Codex.`); onRefresh(); if (result.thread?.id) onToast(`Fork created: ${shortId(String(result.thread.id))}`); onClose(); } catch (caught) { setError(caught instanceof Error ? caught.message : "Native operation was refused"); } finally { setBusy(false); } };
  const applyModel = () => { if (!selected) { setError("Choose a model from the native catalog."); return; } if (selectedEffort && !effortIsSupported(selected, selectedEffort)) { setError("That reasoning effort is not advertised by this model."); return; } void run(`/sessions/${encodeURIComponent(threadId)}/settings`, { model: selected.model, ...(selectedEffort ? { effort: selectedEffort } : {}) }); };
  const readout = command.name === "status" ? session.thread : data;
  const title = command.name === "model" ? "Choose a model" : command.name === "usage" ? "Usage & limits" : command.name === "goal" ? "Native goal" : `/${command.name}`;
  return <div className="modal-backdrop" role="presentation" onMouseDown={(event) => { if (event.currentTarget === event.target) onClose(); }}><div className={`native-panel ${command.name === "model" ? "model-panel" : ""}`} role="dialog" aria-modal="true" aria-labelledby="native-panel-title"><div className="native-panel-head"><div><p className="eyebrow">NATIVE CODEX · 0.173.0</p><h2 id="native-panel-title">{title}</h2><p className="muted">{command.description}</p></div><button className="icon-button" onClick={onClose} aria-label="Close"><X size={18} /></button></div>{error && <p className="form-error"><CircleAlert size={15} /> {error}</p>}{command.name === "model" && <><ModelPicker models={models} selectedModel={selectedModel} selectedEffort={selectedEffort} onModel={(model) => { setSelectedModel(model.model); setSelectedEffort(""); }} onEffort={setSelectedEffort} /><div className="modal-actions model-panel-actions"><button className="secondary-button" onClick={onClose}>Cancel</button><button className="primary-button" disabled={!selected || busy} onClick={applyModel}>{busy ? <LoaderCircle className="spin" size={16} /> : <Check size={16} />} Apply to future turns</button></div></>}{command.name === "new" && <div className="native-action-copy"><p>Use the New session action in the navigation to choose a workspace. Existing sessions are never resumed automatically.</p></div>}{command.name === "plan" && <div className="native-action-copy"><p>Plan mode changes the native collaboration mode for future turns only. The active turn is never rewritten.</p><button className="primary-button" disabled={busy || !selectedModel} onClick={() => void run(`/sessions/${encodeURIComponent(threadId)}/settings`, { mode: "plan", model: selectedModel })}>{busy ? <LoaderCircle className="spin" size={16} /> : <Check size={16} />} Enable plan mode</button>{!selectedModel && <small className="muted">The daemon did not expose the current model, so plan mode is unavailable until it does.</small>}</div>}{command.name === "compact" && <div className="native-action-copy"><p>Codex will compact this loaded conversation using its native operation. This cannot be undone from Pilot.</p><button className="primary-button" disabled={busy} onClick={() => { if (window.confirm("Compact this conversation using native Codex?")) void run(`/sessions/${encodeURIComponent(threadId)}/compact`); }}>Compact conversation</button></div>}{command.name === "archive" && <div className="native-action-copy"><p>Archive this exact session. Its history remains stored, but it leaves the active workspace list.</p><button className="primary-button" disabled={busy} onClick={() => { if (window.confirm("Archive this session?")) void run(`/sessions/${encodeURIComponent(threadId)}/archive`); }}>Archive session</button></div>}{command.name === "rename" && <div className="native-action-copy"><p>Names are stored by native Codex and remain attached to this exact thread.</p><button className="primary-button" disabled={busy} onClick={() => { const name = window.prompt("Session name", titleFor(session.thread)); if (name?.trim()) void run(`/sessions/${encodeURIComponent(threadId)}/name`, { name: name.trim() }); }}>Choose a name</button></div>}{command.name === "fork" && <div className="native-action-copy"><p>Create a separate native thread from this loaded conversation. The source session remains unchanged.</p><button className="primary-button" disabled={busy} onClick={() => { if (window.confirm("Fork this loaded session?")) void run(`/sessions/${encodeURIComponent(threadId)}/fork`); }}>{busy ? <LoaderCircle className="spin" size={16} /> : <GitForkIcon />} Fork session</button></div>}{command.name === "review" && <div className="native-action-copy"><p>Start an inline native review of uncommitted changes in this exact session.</p><button className="primary-button" disabled={busy} onClick={() => { if (window.confirm("Start a native review of uncommitted changes?")) void run(`/sessions/${encodeURIComponent(threadId)}/review`, { target: "uncommittedChanges" }); }}>Review changes</button></div>}{command.name === "goal" && <div className="native-action-copy"><p>{contentText(data?.goal) || "No goal is currently reported."}</p><button className="primary-button" disabled={busy} onClick={() => { const objective = window.prompt("Goal objective", contentText(data?.goal)); if (objective?.trim()) void run(`/sessions/${encodeURIComponent(threadId)}/goal`, { objective: objective.trim(), status: "active" }); }}>Set goal</button><button className="secondary-button" disabled={busy} onClick={() => { if (window.confirm("Clear the native goal?")) void run(`/sessions/${encodeURIComponent(threadId)}/goal`, undefined, "DELETE"); }}>Clear goal</button></div>}{["status", "usage", "skills", "mcp", "permissions", "help"].includes(command.name) && <div className="native-readout"><p>{command.name === "permissions" ? "Native sandbox and approval policies remain owned by Codex. Pilot does not change them." : command.name === "help" ? "Use the command palette to choose a verified operation. Unavailable native commands remain disabled with their limitation." : readout ? "Live native data is available below." : "Loading native data…"}</p>{readout && <details><summary>Show native details</summary><pre>{JSON.stringify(readout, null, 2)}</pre></details>}</div>}<div className="native-panel-foot"><span><ShieldCheck size={14} /> No automatic approval or mutation retry</span><button className="secondary-button" onClick={onClose}>Close</button></div></div></div>;
}

function GitForkIcon() { return <span aria-hidden="true">⑂</span>; }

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
