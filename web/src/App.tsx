import { FormEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  Activity as ActivityIcon,
  Archive,
  ArrowLeft,
  ArrowUpRight,
  BarChart3,
  BookOpen,
  Bot,
  Bell,
  BellRing,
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
  GitBranch,
  Globe2,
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
  Pin,
  RefreshCw,
  Server,
  Shield,
  Search,
  Send,
  Settings,
  ShieldCheck,
  Sparkles,
  Square,
  Sun,
  Smartphone,
  Terminal,
  Wifi,
  WifiOff,
  X,
  Zap,
  Workflow,
} from "lucide-react";
import { CommandPalette } from "./components/CommandPalette";
import { fallbackCommands, NativeCommand } from "./lib/nativeCommands";
import { defaultModel, effortIsSupported, modelForSelection, NativeModel, normalizeModelCatalog, readableEffortLabel } from "./lib/modelCatalog";
import { ServiceWorkerSnapshot, serviceWorkerRegistration, serviceWorkerSnapshot, subscribeToServiceWorker } from "./lib/serviceWorker";
import { APP_VERSION } from "./version";
import { UnifiedConversation } from "./components/UnifiedConversation";
import { AgentPicker } from "./components/AgentPicker";
import { useUnifiedSessions } from "./hooks/useUnifiedSessions";
import { sessionKey, SessionRef } from "./lib/sessionTypes";
import { decodeApiError, errorMessage, isOptionalProviderUnavailable, notifyAuthenticationLoss } from "./lib/apiError";

type Json = Record<string, any>;
type StatusKind = "idle" | "running" | "approval" | "error" | "disconnected" | "unknown";
type SessionRow = { loadedOnDaemon: boolean; thread: Json };
type SessionView = SessionRow & { cwd: string };
type MessageData = { id: string; role: "user" | "assistant" | "tool"; text: string; label?: string };
type Tab = "home" | "workspaces" | "activity" | "usage" | "agents" | "more" | "settings" | "conversation";
type MoreView = "home" | "prompts" | "workflows" | "github" | "agents" | "favorites" | "settings" | "devices" | "hosts" | "notifications" | "connectivity" | "security" | "usage";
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
  if (!response.ok) { notifyAuthenticationLoss(response.status); throw decodeApiError(response.status, payload); }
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
  // thread/turns/list returns the native history newest-first.  Conversation
  // display is chronological so that the latest anchor and reading position
  // have one stable meaning across initial loads and refreshes.
  history.slice().reverse().forEach((entry, entryIndex) => {
    const turn = entry?.turn || entry;
    const turnId = String(turn?.id || entry?.id || entryIndex);
    const items = Array.isArray(turn?.items) ? turn.items : [];
    items.forEach((item: any, itemIndex: number) => {
      const type = String(item?.type || item?.kind || "").toLowerCase();
      const text = contentText(item?.text ?? item?.content ?? item?.message ?? item?.output ?? item?.command);
      if (!text && !type.includes("execution") && !type.includes("change")) return;
      const role = type.includes("user") || type.includes("input") ? "user" : type.includes("execution") || type.includes("change") || type.includes("tool") ? "tool" : "assistant";
      messages.push({ id: `${turnId}:${item?.id || itemIndex}`, role, text: text || type, label: role === "tool" ? item?.title || item?.type || "Activity" : undefined });
    });
    if (!items.length) { const text = contentText(turn?.input ?? turn?.output ?? turn?.message ?? turn?.text); if (text) messages.push({ id: turnId, role: "assistant", text }); }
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
  const [optionalUnavailable, setOptionalUnavailable] = useState(false);
  useEffect(() => { if (!authorized) { setGroups({}); setError(""); setOptionalUnavailable(false); setLoading(false); } }, [authorized]);
  const refresh = useCallback(async () => {
    if (!authorized) return;
    setLoading(true);
    try { const data = await api<{ workspaces: Record<string, SessionRow[]> }>("/sessions"); setGroups(data.workspaces || {}); setError(""); setOptionalUnavailable(false); }
    catch (caught) { setError(errorMessage(caught, "Could not refresh sessions")); setOptionalUnavailable(isOptionalProviderUnavailable(caught)); }
    finally { setLoading(false); }
  }, [authorized]);
  useEffect(() => { void refresh(); const timer = window.setInterval(refresh, 10000); return () => window.clearInterval(timer); }, [refresh]);
  const rows = useMemo(() => Object.entries(groups).flatMap(([cwd, sessions]) => sessions.map((row) => ({ cwd, ...row }))), [groups]);
  return { groups, rows, loading, error, optionalUnavailable, refresh };
}

function App() {
  const [paired, setPaired] = useState<boolean | null>(null);
  const [pairError, setPairError] = useState("");
  const [theme, setTheme] = useState<"dark" | "light">(() => (localStorage.getItem("codexpilot-theme") === "light" ? "light" : "dark"));
  const [tab, setTab] = useState<Tab>("home");
  const [moreView, setMoreView] = useState<MoreView>("home");
  const [moreFocus, setMoreFocus] = useState("");
  const [selectedId, setSelectedId] = useState("");
  const [newSessionOpen, setNewSessionOpen] = useState(false);
  const [toast, setToast] = useState("");
  const [commands, setCommands] = useState<NativeCommand[]>(fallbackCommands);
  const authorized = paired === true;
  const sessionData = useSessions(authorized);
  const unifiedData = useUnifiedSessions(authorized);
  const [unifiedSelected, setUnifiedSelected] = useState<SessionRef | null>(null);
  const selected = sessionData.rows.find((row) => String(row.thread.id) === selectedId);

  useEffect(() => {
    const handleAuthenticationLoss = () => {
      setPaired(false);
      setPairError("This device is no longer authenticated. Pair it again to continue.");
      setSelectedId("");
      setUnifiedSelected(null);
      setTab("home");
    };
    window.addEventListener("codexpilot:authentication-lost", handleAuthenticationLoss);
    void api<{ paired: boolean }>("/auth/state")
      .then((data) => { setPaired(data.paired); if (data.paired) setPairError(""); })
      .catch(() => { setPairError("Could not verify this device’s authentication."); setPaired(false); });
    return () => window.removeEventListener("codexpilot:authentication-lost", handleAuthenticationLoss);
  }, []);
  useEffect(() => { if (!authorized) return; api<CapabilityResponse>("/capabilities").then((data) => { if (data.commands?.length) setCommands(data.commands); }).catch(() => undefined); }, [authorized]);
  useEffect(() => { document.documentElement.dataset.theme = theme; localStorage.setItem("codexpilot-theme", theme); }, [theme]);
  useEffect(() => { const handler = (event: Event) => { const id = (event as CustomEvent<string>).detail; if (id) { setSelectedId(id); setTab("conversation"); } }; window.addEventListener("codexpilot:open-session", handler); return () => window.removeEventListener("codexpilot:open-session", handler); }, []);
  useEffect(() => { const handler = (event: Event) => { const session = (event as CustomEvent<SessionRef>).detail; if (session?.internalSessionId) { setUnifiedSelected(session); setTab("conversation"); } }; window.addEventListener("codexpilot:open-managed-session", handler); return () => window.removeEventListener("codexpilot:open-managed-session", handler); }, []);
  useEffect(() => { const handler = (event: Event) => { const detail = (event as CustomEvent<{ kind?: string; id?: string }>).detail || {}; const view = detail.kind === "workflow" ? "workflows" : detail.kind === "prompt" ? "prompts" : "home"; setMoreFocus(detail.id || ""); setMoreView(view); setTab("more"); }; window.addEventListener("codexpilot:open-more", handler); return () => window.removeEventListener("codexpilot:open-more", handler); }, []);
  useEffect(() => { if (!selected && sessionData.rows[0]) setSelectedId(String(sessionData.rows[0].thread.id)); }, [selected, sessionData.rows]);
  useEffect(() => { if (!toast) return; const timer = window.setTimeout(() => setToast(""), 3000); return () => window.clearTimeout(timer); }, [toast]);
  useEffect(() => { if (tab === "conversation") window.scrollTo({ top: 0, behavior: "auto" }); }, [tab, selectedId]);

  const openSession = (id: string) => { setUnifiedSelected(null); setSelectedId(id); setTab("conversation"); };
  const openUnifiedSession = (session: SessionRef) => { setUnifiedSelected(session); setTab("conversation"); };
  const pair = async (code: string) => {
    try {
      await api("/auth/pair", { method: "POST", body: JSON.stringify({ code }) });
      const state = await api<{ paired: boolean }>("/auth/state");
      if (!state.paired) throw new Error("Pairing was not confirmed by the service.");
      setPaired(true);
      setPairError("");
    } catch (caught) {
      setPairError(caught instanceof Error ? caught.message : "Pairing failed");
    }
  };
  const revoke = async () => { if (!window.confirm("Revoke this device pairing? You will need a new local pairing code to connect again.")) return; try { await api("/auth/revoke", { method: "POST" }); setPaired(false); setToast("Device revoked. Pair again from the service code."); } catch (caught) { setToast(caught instanceof Error ? caught.message : "Could not revoke device"); } };

  if (paired === null) return <Splash />;
  if (!paired) return <PairScreen error={pairError} onPair={pair} />;
  const activeTab = tab === "conversation" && (selected || unifiedSelected) ? "conversation" : tab;
  const openMore = (view: MoreView) => { setMoreFocus(""); setMoreView(view); setTab("more"); };
  const navigate = (next: Tab) => { if (next === "more") { setMoreFocus(""); setMoreView("home"); } setTab(next); };
  return <div className="app-shell"><DesktopNav active={activeTab} rows={sessionData.rows} managedSessions={unifiedData.sessions} selectedId={selectedId} onSelect={openSession} onOpenUnified={openUnifiedSession} onNavigate={navigate} onNew={() => setNewSessionOpen(true)} /><main className={`main-panel ${activeTab === "conversation" ? "is-conversation" : ""}`}>{activeTab !== "conversation" && <AppHeader tab={activeTab} selected={selected?.thread} loading={sessionData.loading} error={sessionData.optionalUnavailable ? "" : sessionData.error} managedSessions={unifiedData.sessions} onRefresh={sessionData.refresh} onTheme={() => setTheme(theme === "dark" ? "light" : "dark")} theme={theme} />}{sessionData.error && !sessionData.optionalUnavailable && activeTab !== "conversation" && <ErrorBanner message={sessionData.error} onRetry={sessionData.refresh} />}{activeTab === "conversation" && unifiedSelected ? <UnifiedConversation session={unifiedSelected} onBack={() => { setUnifiedSelected(null); setTab("home"); }} /> : activeTab === "conversation" && selected ? <Conversation session={selected} commands={commands} onBack={() => setTab("home")} onToast={setToast} onRefresh={sessionData.refresh} /> : activeTab === "home" ? <HomeScreen rows={sessionData.rows} loading={sessionData.loading} error={sessionData.optionalUnavailable ? "" : sessionData.error} nativeUnavailable={sessionData.optionalUnavailable} onNew={() => setNewSessionOpen(true)} onOpen={openSession} onNavigate={navigate} unifiedSessions={unifiedData.sessions} onOpenUnified={openUnifiedSession} /> : activeTab === "workspaces" ? <WorkspacesScreen groups={sessionData.groups} rows={sessionData.rows} managedSessions={unifiedData.sessions} onOpen={openSession} onOpenUnified={openUnifiedSession} onNew={() => setNewSessionOpen(true)} /> : activeTab === "activity" ? <ActivityScreen rows={sessionData.rows} managedSessions={unifiedData.sessions} onOpen={openSession} onOpenUnified={openUnifiedSession} /> : activeTab === "usage" ? <UsageScreen /> : activeTab === "agents" ? <AgentMonitorScreen rows={sessionData.rows} onBack={() => navigate("home")} onOpenUnified={openUnifiedSession} /> : activeTab === "more" ? <MoreScreen view={moreView} focusId={moreFocus} onView={openMore} rows={sessionData.rows} onOpen={openSession} onOpenUnified={openUnifiedSession} theme={theme} onTheme={setTheme} paired={paired} onRevoke={revoke} /> : <SettingsScreen theme={theme} onTheme={(next) => setTheme(next)} paired={paired} onRevoke={revoke} />}</main><MobileTabs active={activeTab} onNavigate={navigate} />{newSessionOpen && <NewSession nativeUnavailable={sessionData.optionalUnavailable} onClose={() => setNewSessionOpen(false)} onCreated={(created) => { setNewSessionOpen(false); if (created.source === "acp" && created.session) openUnifiedSession(created.session); else openSession(created.id); void sessionData.refresh(); void unifiedData.refresh(); }} />}{toast && <div className="toast" role="status"><Check size={16} /> {toast}</div>}</div>;
}

function Splash() { return <div className="splash"><BrandMark large /><div><strong>CodexPilot</strong><span>Getting things ready…</span></div></div>; }

function PairScreen({ error, onPair }: { error: string; onPair: (code: string) => Promise<void> }) {
  const [code, setCode] = useState(""); const [busy, setBusy] = useState(false);
  const [fragmentPairing, setFragmentPairing] = useState(false);
  useEffect(() => {
    const fragment = new URLSearchParams(location.hash.replace(/^#/, ""));
    const value = fragment.get("pair");
    if (!value) return;
    setCode(value); setFragmentPairing(true);
    history.replaceState(null, "", `${location.pathname}${location.search}`);
  }, []);
  const submit = async (event: FormEvent) => { event.preventDefault(); if (!code.trim() || busy) return; setBusy(true); try { await onPair(code.trim()); } finally { setBusy(false); } };
  return <div className="pair-screen"><div className="pair-glow" /><div className="pair-card"><div className="pair-brand"><BrandMark large /><span>CodexPilot</span></div><p className="eyebrow">A QUIET BRIDGE TO YOUR WORKSTATION</p><h1>{fragmentPairing ? "Confirm this workstation." : "Your sessions, wherever you are."}</h1><p className="muted pair-copy">{fragmentPairing ? `Pair with ${location.host}. The one-time code was removed from the URL.` : "Connect this device to your private CodexPilot service. Your conversations stay on your workstation."}</p><form onSubmit={submit}><label htmlFor="pair-code">Device pairing code</label><input id="pair-code" value={code} onChange={(event) => { setCode(event.target.value); setFragmentPairing(false); }} placeholder="Paste your code" autoComplete="one-time-code" autoFocus={!fragmentPairing} /><button className="primary-button primary-wide" type="submit" disabled={!code.trim() || busy}>{busy ? <LoaderCircle className="spin" size={17} /> : <><span>{fragmentPairing ? "Confirm pairing" : "Connect this device"}</span><ArrowUpRight size={17} /></>}</button></form>{error && <p className="form-error"><CircleAlert size={15} /> {error}</p>}<div className="trust-note"><ShieldCheck size={17} /><span>Private by design · no conversation data is cached offline</span></div></div></div>;
}

function DesktopNav({ active, rows, managedSessions, selectedId, onSelect, onOpenUnified, onNavigate, onNew }: { active: Tab; rows: SessionView[]; managedSessions: SessionRef[]; selectedId: string; onSelect: (id: string) => void; onOpenUnified: (session: SessionRef) => void; onNavigate: (tab: Tab) => void; onNew: () => void }) {
  const recent = rows.slice().sort((a, b) => String(b.thread.updatedAt || "").localeCompare(String(a.thread.updatedAt || ""))).slice(0, 4);
  return <aside className="desktop-nav"><div className="nav-brand"><BrandMark /><div><strong>CodexPilot</strong><span>Your calm command center</span></div></div><button className="new-session-button" onClick={onNew}><Plus size={17} /> New session</button><nav className="primary-nav" aria-label="Main navigation"><NavButton icon={<Home size={18} />} label="Home" active={active === "home"} onClick={() => onNavigate("home")} /><NavButton icon={<LayoutGrid size={18} />} label="Projects" active={active === "workspaces"} onClick={() => onNavigate("workspaces")} count={rows.length + managedSessions.length || undefined} /><NavButton icon={<Bot size={18} />} label="Agents" active={active === "agents"} onClick={() => onNavigate("agents")} /><NavButton icon={<ActivityIcon size={18} />} label="Activity" active={active === "activity"} onClick={() => onNavigate("activity")} /><NavButton icon={<BarChart3 size={18} />} label="Usage" active={active === "usage"} onClick={() => onNavigate("usage")} /><NavButton icon={<MoreHorizontal size={18} />} label="More" active={active === "more"} onClick={() => onNavigate("more")} testId="more-primary-nav" /></nav><div className="nav-recent"><div className="nav-section-label"><span>RECENT</span><MoreHorizontal size={15} /></div>{recent.length || managedSessions.length ? <>{recent.map((row) => <button className={`nav-session ${selectedId === String(row.thread.id) ? "selected" : ""}`} key={String(row.thread.id)} onClick={() => onSelect(String(row.thread.id))}><StatusDot status={statusFor(row.thread)} /><span>{titleFor(row.thread)}</span></button>)}{managedSessions.slice(0, 4).map((session) => <button className="nav-session" key={session.key} onClick={() => onOpenUnified(session)}><StatusDot status={session.state === "running" ? "running" : "idle"} /><span>{session.title || session.displayName || session.providerId}</span></button>)}</> : <p className="nav-empty">Your conversations will appear here.</p>}</div><div className="nav-footer"><span><ShieldCheck size={14} /> Private connection</span><span className="nav-version">CodexPilot · local</span></div></aside>;
}
function NavButton({ icon, label, active, onClick, count, testId }: { icon: React.ReactNode; label: string; active: boolean; onClick: () => void; count?: number; testId?: string }) { return <button className={`nav-button ${active ? "active" : ""}`} data-testid={testId} onClick={onClick}>{icon}<span>{label}</span>{count ? <small>{count}</small> : null}</button>; }
function MobileTabs({ active, onNavigate }: { active: Tab; onNavigate: (tab: Tab) => void }) { return <nav className={`mobile-tabs ${active === "conversation" ? "hidden" : ""}`} aria-label="Mobile navigation"><NavButton icon={<Home size={19} />} label="Home" active={active === "home"} onClick={() => onNavigate("home")} /><NavButton icon={<LayoutGrid size={19} />} label="Projects" active={active === "workspaces"} onClick={() => onNavigate("workspaces")} /><NavButton icon={<Bot size={19} />} label="Agents" active={active === "agents"} onClick={() => onNavigate("agents")} /><NavButton icon={<ActivityIcon size={19} />} label="Activity" active={active === "activity"} onClick={() => onNavigate("activity")} /><NavButton icon={<MoreHorizontal size={19} />} label="More" active={active === "more"} onClick={() => onNavigate("more")} testId="more-primary-mobile" /></nav>; }

function AppHeader({ tab, selected, loading, error, managedSessions, onRefresh, onTheme, theme }: { tab: Tab; selected?: Json; loading: boolean; error: string; managedSessions: SessionRef[]; onRefresh: () => void; onTheme: () => void; theme: "dark" | "light" }) {
  const titles: Record<Tab, [string, string]> = { home: ["Home", "Your sessions at a glance"], workspaces: ["Projects", "Every project, right where you left it"], activity: ["Activity", "A calm view of what needs your attention"], usage: ["Usage", "Native limits and observed engineering activity"], agents: ["Agents", "Configured providers and negotiated capabilities"], more: ["More", "Tools for your engineering practice"], settings: ["Settings", "Make Pilot feel like yours"], conversation: [titleFor(selected || {}), "Conversation"] };
  const [title, subtitle] = titles[tab];
  return <header className="topbar"><div className="topbar-title"><span>{title}</span><small>{subtitle}</small></div><div className="top-actions"><QuickFind compact managedSessions={managedSessions} /><span className={`connection-pill ${error ? "attention" : ""}`}><span className="connection-dot" />{error ? "Needs attention" : "Connected"}</span><button className="icon-button" onClick={onRefresh} disabled={loading} aria-label="Refresh sessions"><RefreshCw size={17} className={loading ? "spin" : ""} /></button><button className="icon-button" onClick={onTheme} aria-label="Toggle theme">{theme === "dark" ? <Sun size={17} /> : <Moon size={17} />}</button></div></header>;
}
function QuickFind({ compact = false, managedSessions = [] }: { compact?: boolean; managedSessions?: SessionRef[] }) {
  const [open, setOpen] = useState(false); const [query, setQuery] = useState(""); const [rows, setRows] = useState<SessionView[]>([]); const [commands, setCommands] = useState<NativeCommand[]>(fallbackCommands); const [productivityResults, setProductivityResults] = useState<Json[]>([]);
  useEffect(() => { const keydown = (event: KeyboardEvent) => { if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") { event.preventDefault(); setOpen(true); } if (event.key === "Escape") setOpen(false); }; window.addEventListener("keydown", keydown); return () => window.removeEventListener("keydown", keydown); }, []);
  useEffect(() => { if (!open) return; Promise.all([api<{ workspaces: Record<string, SessionRow[]> }>("/sessions"), api<CapabilityResponse>("/capabilities")]).then(([sessions, capability]) => { setRows(Object.entries(sessions.workspaces || {}).flatMap(([cwd, entries]) => entries.map((entry) => ({ cwd, ...entry })))); if (capability.commands?.length) setCommands(capability.commands); }).catch(() => undefined); }, [open]);
  useEffect(() => { if (!open || !query.trim()) { setProductivityResults([]); return; } const timer = window.setTimeout(() => { void api<Json[]>(`/productivity/search?q=${encodeURIComponent(query.trim())}`).then(setProductivityResults).catch(() => setProductivityResults([])); }, 140); return () => window.clearTimeout(timer); }, [open, query]);
  const normalized = query.trim().toLowerCase(); const managedResults = managedSessions.map((session) => ({ kind: "managed-session", id: session.key, label: session.title || session.displayName || session.providerId, detail: `${session.workspace} · ${session.state || "stored"}`, session })); const results = useMemo(() => { if (!normalized) return rows.slice(0, 8).map((row) => ({ kind: "session", id: String(row.thread.id), label: titleFor(row.thread), detail: workspaceName(row.cwd) })).concat(managedResults.slice(0, 8)); return rows.filter((row) => `${titleFor(row.thread)} ${row.cwd}`.toLowerCase().includes(normalized)).slice(0, 8).map((row) => ({ kind: "session", id: String(row.thread.id), label: titleFor(row.thread), detail: workspaceName(row.cwd) })).concat(managedResults.filter((item) => `${item.label} ${item.detail}`.toLowerCase().includes(normalized))).concat(commands.filter((command) => `${command.name} ${command.description}`.toLowerCase().includes(normalized)).slice(0, 6).map((command) => ({ kind: "command", id: command.name, label: `/${command.name}`, detail: command.description }))).concat(productivityResults.map((result) => ({ kind: String(result.kind || "productivity"), id: String(result.id), label: String(result.label), detail: String(result.detail || "Local productivity item") }))); }, [commands, managedSessions, normalized, productivityResults, rows]);
  const openSession = (id: string) => { window.dispatchEvent(new CustomEvent("codexpilot:open-session", { detail: id })); setOpen(false); setQuery(""); };
  return <><button className={`quick-find-trigger ${compact ? "compact" : ""}`} onClick={() => setOpen(true)} aria-label="Search sessions and commands" title="Search sessions and commands"><Search size={17} /><span>Find anything</span><kbd>⌘ K</kbd></button>{open && <div className="modal-backdrop quick-find-backdrop" role="presentation" onMouseDown={(event) => { if (event.currentTarget === event.target) setOpen(false); }}><div className="quick-find" role="dialog" aria-modal="true" aria-label="Quick find"><div className="quick-find-input"><Search size={18} /><input autoFocus value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Search sessions, prompts or commands…" aria-label="Search sessions, prompts and commands" /><kbd>esc</kbd></div><div className="quick-find-results">{results.length ? results.map((result) => <button key={`${result.kind}-${result.id}`} onClick={() => { if (result.kind === "session") openSession(result.id); else if (result.kind === "managed-session" && "session" in result) { window.dispatchEvent(new CustomEvent("codexpilot:open-managed-session", { detail: result.session })); setOpen(false); } else if (result.kind === "command") setQuery(`/${result.id}`); else { window.dispatchEvent(new CustomEvent("codexpilot:open-more", { detail: { kind: result.kind, id: result.id } })); setOpen(false); } }}><span className="quick-find-kind">{result.kind === "session" ? <MessageCircle size={15} /> : result.kind === "command" ? <CommandIcon size={15} /> : <Sparkles size={15} />}</span><span><strong>{result.label}</strong><small>{result.detail}</small></span><ChevronRight size={15} /></button>) : <p className="muted">No sessions, prompts or commands match that search.</p>}</div><div className="quick-find-foot"><span>Sessions, productivity and verified commands</span><button onClick={() => setOpen(false)}>Close</button></div></div></div>}</>;
}

function StatusDot({ status }: { status: StatusKind }) { return <span className={`status-dot ${status}`} title={statusLabel(status)} />; }
function StatusChip({ status }: { status: StatusKind }) { return <span className={`status-chip ${status}`}><StatusDot status={status} />{statusLabel(status)}</span>; }
function ErrorBanner({ message, onRetry }: { message: string; onRetry: () => void }) { return <div className="error-banner"><CircleAlert size={16} /><span>{message}</span><button onClick={onRetry}>Retry</button></div>; }

function HomeScreen({ rows, loading, error, nativeUnavailable, onNew, onOpen, onNavigate, unifiedSessions, onOpenUnified }: { rows: SessionView[]; loading: boolean; error: string; nativeUnavailable: boolean; onNew: () => void; onOpen: (id: string) => void; onNavigate: (tab: Tab) => void; unifiedSessions: SessionRef[]; onOpenUnified: (session: SessionRef) => void }) {
  const running = rows.filter((row) => statusFor(row.thread) === "running"); const attention = rows.filter((row) => ["approval", "error"].includes(statusFor(row.thread))); const recent = rows.slice().sort((a, b) => String(b.thread.updatedAt || b.thread.createdAt || "").localeCompare(String(a.thread.updatedAt || a.thread.createdAt || ""))).slice(0, 5);
  const managedSessions = unifiedSessions.filter((session) => session.source === "acp");
  return <section className="screen home-screen"><div className="screen-intro home-intro"><div className="intro-kicker"><span className="mini-orbit"><Sparkles size={12} /></span> PRIVATE WORKSTATION</div><h1>Hey, Pilot.</h1><p>Everything is in its place. Pick up where you left off.</p></div>{nativeUnavailable && <div className="availability-card" role="status"><CircleAlert size={16} /><span><strong>Native Codex is unavailable.</strong> Managed agent sessions remain available; install or connect Codex to use native sessions.</span></div>}<section className="welcome-card"><div className="welcome-copy"><div className="welcome-mark"><BrandMark /></div><div><span className="card-kicker">READY WHEN YOU ARE</span><h2>What are we building today?</h2><p>Start a fresh conversation in any workspace, or return to one already in motion.</p></div></div><button className="primary-button" onClick={onNew}><Plus size={17} /> New session</button></section><div className="home-stats"><StatCard icon={<ActivityIcon size={17} />} label="In motion" value={running.length} tone="lavender" /><StatCard icon={<Bell size={17} />} label="Needs you" value={attention.length} tone="gold" /><StatCard icon={<MessageCircle size={17} />} label="Conversations" value={rows.length + managedSessions.length} tone="green" /></div>{managedSessions.length > 0 && <section className="home-section"><SectionHeading title="Managed agent sessions" action="" onAction={() => undefined} /><div className="recent-list">{managedSessions.slice(0, 6).map((session) => <button className="session-row-card" key={session.key} onClick={() => onOpenUnified(session)}><span className="session-row-icon"><Bot size={16} /></span><span className="session-row-copy"><strong>{session.title || session.displayName || session.providerId}</strong><small>{session.workspace} · {session.state || "idle"}</small></span><ChevronRight size={16} /></button>)}</div></section>}{attention.length > 0 && <section className="home-section"><SectionHeading title="Needs your attention" action="See activity" onAction={() => onNavigate("activity")} /><div className="attention-grid">{attention.slice(0, 2).map((row) => <SessionCard key={String(row.thread.id)} row={row} onOpen={onOpen} featured />)}</div></section>}{running.length > 0 && <section className="home-section"><SectionHeading title="In motion" action="See all" onAction={() => onNavigate("activity")} /><div className="session-grid">{running.slice(0, 3).map((row) => <SessionCard key={String(row.thread.id)} row={row} onOpen={onOpen} />)}</div></section>}<section className="home-section"><SectionHeading title="Recently active" action="All workspaces" onAction={() => onNavigate("workspaces")} />{loading && !rows.length && !managedSessions.length ? <LoadingRows /> : recent.length ? <div className="recent-list">{recent.map((row) => <SessionRowCard key={String(row.thread.id)} row={row} onOpen={onOpen} />)}</div> : managedSessions.length ? null : <EmptyState icon={<Compass size={23} />} title="A clean slate" text={error ? "Could not load native sessions." : "Start a session and your conversations will live here."} action="Start a session" onAction={onNew} />}</section></section>;
}
function StatCard({ icon, label, value, tone }: { icon: React.ReactNode; label: string; value: number; tone: string }) { return <div className={`stat-card ${tone}`}><span className="stat-icon">{icon}</span><div><strong>{value}</strong><span>{label}</span></div></div>; }
function SectionHeading({ title, action, onAction }: { title: string; action?: string; onAction?: () => void }) { return <div className="section-heading"><h2>{title}</h2>{action && onAction && <button onClick={onAction}>{action}<ArrowUpRight size={14} /></button>}</div>; }
function SessionCard({ row, onOpen, featured = false }: { row: SessionView; onOpen: (id: string) => void; featured?: boolean }) { const status = statusFor(row.thread); return <button className={`session-card-large ${featured ? "featured" : ""}`} onClick={() => onOpen(String(row.thread.id))}><div className="session-card-top"><span className="workspace-label"><Folder size={14} />{workspaceName(row.cwd)}</span><StatusChip status={status} /></div><h3>{titleFor(row.thread)}</h3><p>{previewFor(row.thread)}</p><div className="session-card-bottom"><span>{statusDescription(status)}</span><span>{latestActivity(row.thread)}</span></div></button>; }
function SessionRowCard({ row, onOpen }: { row: SessionView; onOpen: (id: string) => void }) { const status = statusFor(row.thread); return <button className="session-row-card" onClick={() => onOpen(String(row.thread.id))}><span className="session-row-icon"><MessageCircle size={17} /></span><span className="session-row-copy"><strong>{titleFor(row.thread)}</strong><small>{workspaceName(row.cwd)} · {previewFor(row.thread)}</small></span><span className="session-row-meta"><StatusDot status={status} /><small>{latestActivity(row.thread)}</small></span><ChevronRight size={17} className="row-arrow" /></button>; }

function WorkspacesScreen({ groups, rows, managedSessions, onOpen, onOpenUnified, onNew }: { groups: Record<string, SessionRow[]>; rows: SessionView[]; managedSessions: SessionRef[]; onOpen: (id: string) => void; onOpenUnified: (session: SessionRef) => void; onNew: () => void }) {
  const [query, setQuery] = useState(""); const [expanded, setExpanded] = useState<Set<string>>(() => new Set(Object.keys(groups).slice(0, 3)));
  const filtered = Object.entries(groups).filter(([cwd, entries]) => !query.trim() || cwd.toLowerCase().includes(query.toLowerCase()) || entries.some((entry) => titleFor(entry.thread).toLowerCase().includes(query.toLowerCase())));
  useEffect(() => { setExpanded((current) => new Set([...current].filter((cwd) => groups[cwd]))); }, [groups]);
  return <section className="screen workspaces-screen"><div className="screen-intro split-intro"><div><div className="intro-kicker"><Folder size={13} /> YOUR WORKSPACES</div><h1>Where the work lives.</h1><p>{rows.length || managedSessions.length ? `${rows.length + managedSessions.length} conversations across your connected workspaces.` : "Your connected workspaces will appear here."}</p></div><button className="primary-button compact-button" onClick={onNew}><Plus size={17} /><span>New session</span></button></div><div className="search-box"><Search size={17} /><input value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Search workspaces or sessions" aria-label="Search workspaces or sessions" />{query && <button onClick={() => setQuery("")} aria-label="Clear search"><X size={15} /></button>}</div><div className="workspace-stack">{filtered.map(([cwd, entries]) => { const isOpen = expanded.has(cwd); const workspaceStatus = entries.some((entry) => statusFor(entry.thread) === "running") ? "running" : entries.some((entry) => statusFor(entry.thread) === "approval") ? "approval" : "idle"; return <section className={`workspace-panel ${isOpen ? "open" : ""}`} key={cwd}><button className="workspace-panel-head" onClick={() => setExpanded((current) => { const next = new Set(current); if (next.has(cwd)) next.delete(cwd); else next.add(cwd); return next; })}><span className="workspace-icon"><Folder size={18} /></span><span className="workspace-panel-copy"><strong>{workspaceName(cwd)}</strong><small>{cwd}</small></span><span className="workspace-panel-meta"><StatusDot status={workspaceStatus as StatusKind} /><span>{entries.length} {entries.length === 1 ? "session" : "sessions"}</span><ChevronDown size={17} className="workspace-chevron" /></span></button>{isOpen && <div className="workspace-sessions">{entries.map((entry) => <SessionRowCard key={String(entry.thread.id)} row={{ cwd, ...entry }} onOpen={onOpen} />)}</div>}</section>; })}{!filtered.length && !managedSessions.length && <EmptyState icon={<Search size={23} />} title="No matches" text="Try a workspace name or conversation title." />}</div>{managedSessions.length > 0 && <section className="home-section"><SectionHeading title="Managed sessions" /><div className="recent-list">{managedSessions.filter((session) => !query.trim() || `${session.workspace} ${session.title || ""}`.toLowerCase().includes(query.toLowerCase())).map((session) => <button className="session-row-card" key={session.key} onClick={() => onOpenUnified(session)}><span className="session-row-icon"><Bot size={16} /></span><span className="session-row-copy"><strong>{session.title || session.displayName || session.providerId}</strong><small>{session.workspace} · {session.state || "stored"}</small></span><ChevronRight size={17} /></button>)}</div></section>}<p className="screen-footnote"><ShieldCheck size={14} /> Historical sessions are read-only. New sessions are always explicit.</p></section>;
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

type PromptRecord = { id: string; title: string; body: string; description?: string; category?: string; tags?: string[]; favorite?: boolean; builtin?: boolean; lastUsedAt?: number };
type WorkflowRecord = { id: string; name: string; description?: string; builtin?: boolean; steps: { id: string; title: string; instructions: string; checkpoint?: boolean }[] };

function MoreScreen({ view, focusId, onView, rows, onOpen, onOpenUnified, theme, onTheme, paired, onRevoke }: { view: MoreView; focusId: string; onView: (view: MoreView) => void; rows: SessionView[]; onOpen: (id: string) => void; onOpenUnified: (session: SessionRef) => void; theme: "dark" | "light"; onTheme: (theme: "dark" | "light") => void; paired: boolean; onRevoke: () => void }) {
  if (view === "prompts") return <PromptLibraryScreen focusId={focusId} onBack={() => onView("home")} onOpenPrompt={(body) => window.dispatchEvent(new CustomEvent("codexpilot:insert-composer", { detail: body }))} />;
  if (view === "workflows") return <WorkflowScreen focusId={focusId} rows={rows} onBack={() => onView("home")} />;
  if (view === "github") return <GithubScreen rows={rows} onBack={() => onView("home")} />;
  if (view === "agents") return <AgentMonitorScreen rows={rows} onBack={() => onView("home")} onOpenUnified={onOpenUnified} />;
  if (view === "favorites") return <FavoritesScreen rows={rows} onOpen={onOpen} onBack={() => onView("home")} />;
  if (view === "devices") return <DeviceManagerScreen onBack={() => onView("home")} />;
  if (view === "hosts") return <HostsScreen onBack={() => onView("home")} />;
  if (view === "notifications") return <NotificationsScreen onBack={() => onView("home")} />;
  if (view === "connectivity") return <ConnectivityScreen onBack={() => onView("home")} />;
  if (view === "security") return <SecurityActivityScreen onBack={() => onView("home")} />;
  if (view === "usage") return <UsageScreen />;
  if (view === "settings") return <SettingsScreen theme={theme} onTheme={onTheme} paired={paired} onRevoke={onRevoke} />;
  const items = [
    ["prompts", <BookOpen size={20} />, "Prompt library", "Reusable prompts with explicit variables."],
    ["workflows", <Workflow size={20} />, "Workflows", "Manual, durable engineering checklists."],
    ["github", <GitBranch size={20} />, "GitHub center", "Read-only repository and CI metadata."],
    ["agents", <Bot size={20} />, "Agent monitor", "Verified native agent events only."],
    ["favorites", <Pin size={20} />, "Pinned & recent", "Your local shortcuts, never native history."],
    ["devices", <Smartphone size={20} />, "Devices", "Independent trusted-device access."],
    ["hosts", <Globe2 size={20} />, "Hosts", "Switch between direct trusted origins."],
    ["notifications", <BellRing size={20} />, "Notifications", "Foreground inbox and push readiness."],
    ["connectivity", <Wifi size={20} />, "Connectivity", "Private HTTPS and VPN guidance."],
    ["security", <Shield size={20} />, "Security activity", "Bounded local trust events."],
    ["usage", <BarChart3 size={20} />, "Usage", "Native limits and observed engineering activity."],
    ["settings", <Settings size={20} />, "Settings", "Appearance, connection and device access."],
  ] as const;
  return <section className="screen more-screen" data-testid="more-root"><div className="screen-intro"><div className="intro-kicker"><Sparkles size={13} /> YOUR TOOLKIT</div><h1>More, when you need it.</h1><p>Small tools that help your engineering practice stay thoughtful and focused.</p></div><div className="more-grid">{items.map(([id, icon, title, detail]) => <button className="more-card" key={id} onClick={() => onView(id)}><span className="more-card-icon">{icon}</span><span><strong>{title}</strong><small>{detail}</small></span><ChevronRight size={17} /></button>)}</div><div className="more-note"><ShieldCheck size={15} /><span>Productivity data stays in a local 0600 SQLite store. Native Codex sessions remain untouched.</span></div></section>;
}

type DeviceRecord = { id: string; name: string; createdAt: number; lastSeen: number; current: boolean };

function DeviceManagerScreen({ onBack }: { onBack: () => void }) {
  const [devices, setDevices] = useState<DeviceRecord[]>([]); const [pairing, setPairing] = useState<Json | null>(null); const [error, setError] = useState(""); const [busy, setBusy] = useState(false);
  const load = useCallback(() => { void api<Json>("/auth/devices").then((data) => setDevices(Array.isArray(data.devices) ? data.devices : [])).catch((caught) => setError(caught instanceof Error ? caught.message : "Device list unavailable")); }, []);
  useEffect(load, [load]);
  const createPairing = async () => { setBusy(true); try { setPairing(await api<Json>("/auth/pairing", { method: "POST", body: JSON.stringify({}) })); setError(""); } catch (caught) { setError(caught instanceof Error ? caught.message : "Could not create pairing code"); } finally { setBusy(false); } };
  const rename = async (device: DeviceRecord) => { const name = window.prompt("Device name", device.name); if (!name?.trim()) return; try { await api(`/auth/devices/${encodeURIComponent(device.id)}`, { method: "PUT", body: JSON.stringify({ name }) }); load(); } catch (caught) { setError(caught instanceof Error ? caught.message : "Could not rename device"); } };
  const revoke = async (device: DeviceRecord) => { if (!window.confirm(`Revoke ${device.name}? This cannot be undone on that device.`)) return; try { const result = await api<Json>(`/auth/devices/${encodeURIComponent(device.id)}`, { method: "DELETE" }); if (result.current) window.location.reload(); else load(); } catch (caught) { setError(caught instanceof Error ? caught.message : "Could not revoke device"); } };
  const revokeOthers = async () => { if (!window.confirm("Revoke every other trusted device?")) return; try { await api("/auth/devices/revoke-others", { method: "POST", body: JSON.stringify({}) }); load(); } catch (caught) { setError(caught instanceof Error ? caught.message : "Could not revoke other devices"); } };
  return <section className="screen ecosystem-screen"><button className="back-link" onClick={onBack}><ArrowLeft size={16} /> More</button><div className="screen-intro"><div className="intro-kicker"><Smartphone size={13} /> TRUSTED DEVICES</div><h1>Your devices, your call.</h1><p>Each device has its own credential. Revoking access never stops native Codex work.</p></div><div className="ecosystem-actions"><button className="primary-button" onClick={() => void createPairing()} disabled={busy}><Plus size={16} /> Pair another device</button>{devices.length > 1 && <button className="secondary-button" onClick={() => void revokeOthers()}>Revoke other devices</button>}</div>{pairing && <div className="pairing-code-card"><span className="card-kicker">ONE-TIME CODE · EXPIRES {new Date(Number(pairing.expiresAt) * 1000).toLocaleTimeString()}</span><strong>{pairing.pairingCode}</strong><p>Open CodexPilot on the new device at this host and enter this code. It will be consumed once.</p><button className="secondary-button" onClick={() => void navigator.clipboard?.writeText(String(pairing.pairingCode))}><Copy size={14} /> Copy code</button></div>}{error && <ErrorBanner message={error} onRetry={load} />}<div className="ecosystem-list">{devices.map((device) => <article className="ecosystem-card" key={device.id}><span className="ecosystem-icon"><Smartphone size={18} /></span><div><strong>{device.name}</strong><small>{device.current ? "This device" : "Trusted device"} · Paired {formatDate(device.createdAt)} · Seen {formatRelative(device.lastSeen)}</small></div><span className="ecosystem-card-actions"><button className="icon-button" onClick={() => void rename(device)} aria-label={`Rename ${device.name}`}><Settings size={15} /></button><button className="icon-button danger-icon" onClick={() => void revoke(device)} aria-label={`Revoke ${device.name}`}><X size={15} /></button></span></article>)}</div><p className="screen-footnote"><ShieldCheck size={14} /> Credentials are HttpOnly cookies and are never shown or stored in browser storage.</p></section>;
}

type HostEntry = { id: string; name: string; url: string; favorite: boolean; addedAt: number };

function HostsScreen({ onBack }: { onBack: () => void }) {
  const [host, setHost] = useState<Json | null>(null); const [hosts, setHosts] = useState<HostEntry[]>(() => readHosts()); const [error, setError] = useState("");
  useEffect(() => { void api<Json>("/host").then(setHost).catch(() => setError("Current host information is unavailable")); }, []);
  const persist = (next: HostEntry[]) => { setHosts(next); localStorage.setItem("codexpilot-host-directory", JSON.stringify(next)); };
  const add = () => { const raw = window.prompt("Trusted HTTPS host URL", "https://"); if (!raw) return; const parsed = safeHostUrl(raw); if (!parsed) { setError("Use an HTTPS host URL without credentials, redirects or paths."); return; } const name = window.prompt("Host name", parsed.hostname) || parsed.hostname; persist([...hosts, { id: crypto.randomUUID?.() || `${Date.now()}`, name: name.trim().slice(0, 80), url: parsed.origin, favorite: false, addedAt: Date.now() }]); setError(""); };
  const remove = (id: string) => { if (window.confirm("Remove this host from the local directory?")) persist(hosts.filter((item) => item.id !== id)); };
  const toggle = (id: string) => persist(hosts.map((item) => item.id === id ? { ...item, favorite: !item.favorite } : item));
  return <section className="screen ecosystem-screen"><button className="back-link" onClick={onBack}><ArrowLeft size={16} /> More</button><div className="screen-intro split-intro"><div><div className="intro-kicker"><Globe2 size={13} /> HOST DIRECTORY</div><h1>Keep every workstation distinct.</h1><p>Hosts are direct HTTPS origins. CodexPilot never proxies or copies credentials between them.</p></div><button className="primary-button compact-button" onClick={add} aria-label="Add host"><Plus size={16} /><span>Add host</span></button></div>{host && <div className="host-identity-card"><span className="ecosystem-icon"><Server size={19} /></span><div><strong>{host.hostName}</strong><small>Current host · {host.hostId} · Codex {host.codexProtocolVersion}</small></div><span className="status-chip idle"><span className="status-dot idle" /> {host.secureOrigin ? "Secure" : "Loopback"}</span></div>}{error && <ErrorBanner message={error} onRetry={() => setError("")} />}<div className="ecosystem-list">{hosts.length ? hosts.map((item) => <article className="ecosystem-card" key={item.id}><span className="ecosystem-icon"><Globe2 size={18} /></span><div><strong>{item.name}</strong><small>{item.url} · Direct origin · status unknown until opened</small></div><span className="ecosystem-card-actions"><button className={item.favorite ? "selected icon-button" : "icon-button"} onClick={() => toggle(item.id)} aria-label={`Favorite ${item.name}`}><Pin size={15} /></button><a className="icon-button" href={item.url} aria-label={`Open ${item.name}`}><ArrowUpRight size={15} /></a><button className="icon-button danger-icon" onClick={() => remove(item.id)} aria-label={`Remove ${item.name}`}><X size={15} /></button></span></article>) : <EmptyState icon={<Globe2 size={23} />} title="No additional hosts" text="Add another trusted HTTPS origin when you deploy CodexPilot elsewhere." />}</div><p className="screen-footnote"><ShieldCheck size={14} /> A host switch changes origin and authentication context. Pair independently on the destination host.</p></section>;
}

type PushStatus = {
  supported: boolean;
  secureOrigin: boolean;
  vapid: { configured: boolean; subjectConfigured: boolean; publicKey?: string };
  subscription: { subscribed: boolean; lastAttempt?: number; lastOutcome?: string; lastDetail?: string };
  preferences: { enabled: boolean; completed: boolean; failed: boolean; approval: boolean; goal: boolean; usage: boolean };
};

type PushStage = "Checking browser capabilities" | "Requesting notification permission" | "Checking service worker" | "Retrieving existing subscription" | "Connecting to browser push service" | "Registering device subscription" | "Verifying subscription" | "Enabled" | "Failed" | "Timed out";
type PushDiagnostics = {
  secureContext: boolean;
  standalone: boolean;
  permission: NotificationPermission;
  serviceWorker: ServiceWorkerSnapshot;
  pushManager: boolean;
  existingSubscription: boolean | null;
  vapidAvailable: boolean;
  operation: PushStage;
  elapsedMs: number;
  note?: string;
};

class PushTimeout extends Error {
  constructor(readonly stage: PushStage) { super(`${stage} timed out`); this.name = "PushTimeout"; }
}

function sanitizedPushError(error: unknown, fallback: string) {
  const name = error instanceof DOMException ? error.name : error instanceof Error ? error.name : "Error";
  const raw = error instanceof Error ? error.message : fallback;
  const message = raw.replace(/https?:\/\/[^\s]+/gi, "[redacted URL]").replace(/[\r\n]+/g, " ").slice(0, 180);
  return { name: name.slice(0, 80), message: message || fallback };
}

function pushStandalone() {
  return window.matchMedia("(display-mode: standalone)").matches || Boolean((navigator as Navigator & { standalone?: boolean }).standalone);
}

function initialPushDiagnostics(status: PushStatus | null, worker: ServiceWorkerSnapshot): PushDiagnostics {
  return {
    secureContext: window.isSecureContext,
    standalone: pushStandalone(),
    permission: "Notification" in window ? Notification.permission : "denied",
    serviceWorker: worker,
    pushManager: "PushManager" in window,
    existingSubscription: null,
    vapidAvailable: Boolean(status?.vapid.publicKey),
    operation: "Checking browser capabilities",
    elapsedMs: 0,
  };
}

function boundedNative<T>(promise: Promise<T>, stage: PushStage, timeoutMs: number, onLate?: (value: T) => void) {
  let settled = false;
  const guarded = promise.then((value) => {
    if (settled) onLate?.(value);
    return value;
  });
  return new Promise<T>((resolve, reject) => {
    const timer = window.setTimeout(() => { settled = true; reject(new PushTimeout(stage)); }, timeoutMs);
    guarded.then((value) => { if (settled) return; settled = true; window.clearTimeout(timer); resolve(value); }, (error) => { if (settled) return; settled = true; window.clearTimeout(timer); reject(error); });
  });
}

function boundedApi<T>(path: string, init: RequestInit, stage: PushStage, timeoutMs: number) {
  const controller = new AbortController();
  let settled = false;
  const request = api<T>(path, { ...init, signal: controller.signal });
  return new Promise<T>((resolve, reject) => {
    const timer = window.setTimeout(() => { settled = true; controller.abort(); reject(new PushTimeout(stage)); }, timeoutMs);
    request.then((value) => { if (settled) return; settled = true; window.clearTimeout(timer); resolve(value); }, (error) => { if (settled) return; settled = true; window.clearTimeout(timer); reject(error); });
  });
}

function compatibleSubscription(subscription: PushSubscription, expected: Uint8Array) {
  const actual = (subscription.options as PushSubscriptionOptions & { applicationServerKey?: BufferSource }).applicationServerKey;
  if (!actual) return true;
  const view = actual instanceof ArrayBuffer ? null : actual as ArrayBufferView;
  const bytes = actual instanceof ArrayBuffer ? new Uint8Array(actual) : new Uint8Array(view!.buffer as ArrayBuffer, view!.byteOffset, view!.byteLength);
  return bytes.length === expected.length && bytes.every((value, index) => value === expected[index]);
}

function decodeBase64Url(value: string) {
  const normalized = value.replace(/-/g, "+").replace(/_/g, "/") + "===".slice((value.length + 3) % 4);
  const binary = window.atob(normalized);
  return Uint8Array.from(binary, (character) => character.charCodeAt(0));
}

function NotificationsScreen({ onBack }: { onBack: () => void }) {
  const [status, setStatus] = useState<PushStatus | null>(null);
  const [permission, setPermission] = useState<NotificationPermission>(() => "Notification" in window ? Notification.permission : "denied");
  const [worker, setWorker] = useState<ServiceWorkerSnapshot>(() => serviceWorkerSnapshot());
  const [diagnostics, setDiagnostics] = useState<PushDiagnostics>(() => initialPushDiagnostics(null, serviceWorkerSnapshot()));
  const [busy, setBusy] = useState(false); const [error, setError] = useState(""); const [message, setMessage] = useState("");
  const operationRef = useRef(0); const busyRef = useRef(false); const timedOutOperationRef = useRef(0); const startedAtRef = useRef(0);
  const supported = "Notification" in window && "serviceWorker" in navigator && "PushManager" in window;
  const load = useCallback(async () => { try { const next = await api<PushStatus>("/auth/push/status"); setStatus(next); setDiagnostics((current) => ({ ...current, vapidAvailable: Boolean(next.vapid.publicKey), permission: "Notification" in window ? Notification.permission : "denied" })); } catch (caught) { setError(caught instanceof Error ? caught.message : "Push status unavailable"); } }, []);
  useEffect(() => { void load(); }, [load]);
  useEffect(() => { const unsubscribe = subscribeToServiceWorker((next) => { setWorker(next); setDiagnostics((current) => ({ ...current, serviceWorker: next })); }); void serviceWorkerRegistration().catch(() => undefined); return unsubscribe; }, []);
  useEffect(() => { if (!busy) return; const timer = window.setInterval(() => setDiagnostics((current) => ({ ...current, elapsedMs: Math.round(performance.now() - startedAtRef.current) })), 100); return () => window.clearInterval(timer); }, [busy]);
  const enable = async () => {
    if (busy || busyRef.current) return;
    const operation = ++operationRef.current; startedAtRef.current = performance.now(); timedOutOperationRef.current = 0;
    const update = (nextOperation: PushStage, patch: Partial<PushDiagnostics> = {}) => { if (operation === operationRef.current) setDiagnostics((current) => ({ ...current, ...patch, operation: nextOperation, elapsedMs: Math.round(performance.now() - startedAtRef.current) })); };
    busyRef.current = true; setDiagnostics(initialPushDiagnostics(status, worker)); setBusy(true); setError(""); setMessage("");
    try {
      update("Checking browser capabilities", { secureContext: window.isSecureContext, standalone: pushStandalone(), pushManager: "PushManager" in window, permission: "Notification" in window ? Notification.permission : "denied", vapidAvailable: Boolean(status?.vapid.publicKey) });
      if (!supported || !window.isSecureContext) throw new Error("Push requires Push API on a trusted HTTPS origin.");
      if (!status?.vapid.publicKey) throw new Error("The host has not published a VAPID application key.");
      let nextPermission = Notification.permission;
      if (nextPermission === "default") {
        update("Requesting notification permission");
        nextPermission = await boundedNative(Notification.requestPermission(), "Requesting notification permission", 12_000);
      }
      setPermission(nextPermission); update("Checking service worker", { permission: nextPermission });
      if (nextPermission !== "granted") throw new Error("Notification permission was not granted. Check the iPhone notification settings for CodexPilot.");
      const registered = await boundedNative(serviceWorkerRegistration(), "Checking service worker", 12_000);
      const registration = registered.active ? registered : await boundedNative(navigator.serviceWorker.ready, "Checking service worker", 12_000);
      const nextWorker = serviceWorkerSnapshot(); setWorker(nextWorker); update("Retrieving existing subscription", { serviceWorker: nextWorker });
      if (!registration.pushManager) throw new Error("The active service worker does not expose PushManager.");
      const expectedKey = decodeBase64Url(status.vapid.publicKey);
      let subscription = await boundedNative(registration.pushManager.getSubscription(), "Retrieving existing subscription", 8_000);
      update("Retrieving existing subscription", { existingSubscription: Boolean(subscription) });
      if (subscription && !compatibleSubscription(subscription, expectedKey)) throw new Error("An existing browser subscription uses a different application key. It was left unchanged; reset it from iPhone site notification settings before trying again.");
      if (!subscription) {
        update("Connecting to browser push service");
        const subscriptionPromise = registration.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: expectedKey });
        subscription = await boundedNative(subscriptionPromise, "Connecting to browser push service", 20_000, (late) => {
          if (timedOutOperationRef.current === operation) setDiagnostics((current) => ({ ...current, existingSubscription: true, note: "The browser completed subscription creation after the deadline. No registration was retried; press Enable again to reconcile it." }));
          return late;
        });
        update("Connecting to browser push service", { existingSubscription: true });
      }
      update("Registering device subscription");
      await boundedApi("/auth/push", { method: "POST", body: JSON.stringify(subscription.toJSON()) }, "Registering device subscription", 10_000);
      update("Verifying subscription");
      const verified = await boundedApi<PushStatus>("/auth/push/status", {}, "Verifying subscription", 8_000);
      setStatus(verified); setPermission(nextPermission); update("Enabled", { vapidAvailable: Boolean(verified.vapid.publicKey), existingSubscription: true });
      setMessage("This device is subscribed. Delivery still depends on the browser push service and configured VAPID sender.");
    } catch (caught) {
      const timedOut = caught instanceof PushTimeout;
      if (timedOut) timedOutOperationRef.current = operation;
      const detail = sanitizedPushError(caught, timedOut ? `${(caught as PushTimeout).stage} timed out` : "Could not enable notifications");
      const failedStage = timedOut ? "Timed out" : "Failed";
      setDiagnostics((current) => ({ ...current, operation: failedStage, elapsedMs: Math.round(performance.now() - startedAtRef.current), note: detail.message }));
      setError(`${timedOut ? `${(caught as PushTimeout).stage} timed out` : detail.message} (${detail.name}).`);
    } finally { if (operation === operationRef.current) { busyRef.current = false; setBusy(false); } }
  };
  const unsubscribe = async () => {
    setBusy(true); setError(""); setMessage("");
    try { const registration = await navigator.serviceWorker.ready; const subscription = await registration.pushManager.getSubscription(); if (subscription) { await api("/auth/push", { method: "DELETE", body: JSON.stringify({ endpoint: subscription.endpoint }) }); await subscription.unsubscribe(); } await load(); setMessage("Notifications are disabled for this device."); }
    catch (caught) { setError(caught instanceof Error ? caught.message : "Could not unsubscribe"); }
    finally { setBusy(false); }
  };
  const test = async () => { setBusy(true); setError(""); setMessage(""); try { const result = await api<{ outcome: { status: string; detail?: string } }>("/auth/push/test", { method: "POST" }); setMessage(`Test delivery: ${result.outcome.status}${result.outcome.detail ? ` · ${result.outcome.detail}` : ""}`); await load(); } catch (caught) { setError(caught instanceof Error ? caught.message : "Test delivery failed"); } finally { setBusy(false); } };
  const updatePreferences = async (key: keyof PushStatus["preferences"], value: boolean) => { if (!status) return; const preferences = { ...status.preferences, [key]: value }; setStatus({ ...status, preferences }); try { await api("/auth/push/preferences", { method: "PUT", body: JSON.stringify(preferences) }); } catch (caught) { setError(caught instanceof Error ? caught.message : "Could not save notification preferences"); await load(); } };
  const sub = status?.subscription;
  const diagnosticRows = [["Secure context", diagnostics.secureContext ? "Yes" : "No"], ["Standalone PWA", diagnostics.standalone ? "Yes" : "No"], ["Permission", diagnostics.permission], ["Service worker", diagnostics.serviceWorker.state], ["Active worker", diagnostics.serviceWorker.active ? "Yes" : "No"], ["Controller", diagnostics.serviceWorker.controller ? "Yes" : "No"], ["PushManager", diagnostics.pushManager ? "Yes" : "No"], ["Existing subscription", diagnostics.existingSubscription === null ? "Not checked" : diagnostics.existingSubscription ? "Available" : "None"], ["VAPID public key", diagnostics.vapidAvailable ? "Available" : "Unavailable"], ["Elapsed", `${(diagnostics.elapsedMs / 1000).toFixed(1)}s`]];
  return <section className="screen ecosystem-screen notifications-screen"><button className="back-link" onClick={onBack}><ArrowLeft size={16} /> More</button><div className="screen-intro"><div className="intro-kicker"><BellRing size={13} /> NOTIFICATIONS</div><h1>Attention, gently.</h1><p>Background delivery is opt-in, encrypted and generic. Permission is requested only when you choose Enable.</p></div>{error && <ErrorBanner message={error} onRetry={() => { setError(""); void load(); }} />}{message && <div className="info-card"><Check size={18} /><div><strong>{message}</strong></div></div>}<div className="push-status-grid"><div className="setting-card ecosystem-setting"><div className="setting-leading"><span className="setting-icon"><Bell size={17} /></span><span><strong>Browser support</strong><small>{supported && window.isSecureContext ? "Push API available on this trusted origin." : "Requires Push API and trusted HTTPS."}</small></span></div><span className={`status-chip ${supported && window.isSecureContext ? "idle" : "warning"}`}>{supported && window.isSecureContext ? "Available" : "Unavailable"}</span></div><div className="setting-card ecosystem-setting"><div className="setting-leading"><span className="setting-icon"><ShieldCheck size={17} /></span><span><strong>VAPID sender</strong><small>{status?.vapid.subjectConfigured ? "Application subject configured." : "Operator subject is not configured."}</small></span></div><span className={`status-chip ${status?.vapid.configured ? "idle" : "warning"}`}>{status?.vapid.configured ? "Ready" : "Setup needed"}</span></div></div><div className="setting-card ecosystem-setting push-control"><div className="setting-leading"><span className="setting-icon"><Smartphone size={17} /></span><span><strong>{sub?.subscribed ? "This device is subscribed" : "Enable on this device"}</strong><small>{permission === "denied" ? "Permission is denied in browser settings." : sub?.subscribed ? "Subscription is bound to this authenticated device." : "Ask iPhone for permission, then register this device subscription."}</small></span></div>{sub?.subscribed ? <div className="button-row"><button className="secondary-button" onClick={() => void test()} disabled={busy}>Send test</button><button className="secondary-button" onClick={() => void unsubscribe()} disabled={busy}>Unsubscribe</button></div> : <button className="primary-button compact-button" onClick={() => void enable()} disabled={busy || !supported || !status?.vapid.publicKey} aria-busy={busy}>{busy ? `${diagnostics.operation}…` : "Enable"}</button>}</div><details className="push-diagnostics" open={busy || diagnostics.operation === "Failed" || diagnostics.operation === "Timed out"}><summary><span><CircleAlert size={15} /> Subscription diagnostics</span><strong className={diagnostics.operation === "Enabled" ? "diagnostic-success" : diagnostics.operation === "Failed" || diagnostics.operation === "Timed out" ? "diagnostic-error" : ""}>{diagnostics.operation}</strong></summary><div className="diagnostic-grid">{diagnosticRows.map(([label, value]) => <span key={label}><small>{label}</small><strong>{value}</strong></span>)}</div>{diagnostics.serviceWorker.scope && <p className="diagnostic-note">Service-worker scope is available. Registration errors are shown here without exposing subscription data.</p>}{diagnostics.note && <p className="diagnostic-note">{diagnostics.note}</p>}</details>{status && <div className="setting-card preference-card"><div className="section-heading"><h2>Notification preferences</h2><span className="muted preference-device-label">This device</span></div>{([["enabled", "All notifications"], ["completed", "Task completed"], ["failed", "Task failed"], ["approval", "Approval requested"], ["goal", "Goal completed"], ["usage", "Usage warnings"]] as const).map(([key, label]) => <label className="preference-row" key={key}><span>{label}</span><input type="checkbox" checked={status.preferences[key]} onChange={(event) => void updatePreferences(key, event.target.checked)} /></label>)}</div>}<div className="info-card"><ShieldCheck size={18} /><div><strong>Private payloads only</strong><p>CodexPilot sends generic event kinds only. Prompts, commands, source, paths, session IDs, credentials and approval actions never appear in a push payload. Tapping a notification only opens the authenticated app.</p></div></div><p className="screen-footnote">A successful push-service response means submitted, not that an iPhone displayed the notification. Set <code>CODEXPILOT_VAPID_SUBJECT</code> to an operator-owned <code>mailto:</code> or HTTPS subject before testing delivery.</p></section>;
}

function ConnectivityScreen({ onBack }: { onBack: () => void }) {
  const secure = location.protocol === "https:"; const [data, setData] = useState<Json | null>(null); useEffect(() => { void api<Json>("/connections").then(setData).catch(() => setData(null)); }, []); const providers = Array.isArray(data?.providers) ? data.providers as Json[] : []; const configured = data?.configuredProvider as Json | null | undefined; return <section className="screen ecosystem-screen"><button className="back-link" onClick={onBack}><ArrowLeft size={16} /> More</button><div className="screen-intro"><div className="intro-kicker"><Wifi size={13} /> CONNECTION</div><h1>Private by default.</h1><p>CodexPilot connects directly to the selected host through your existing LAN or VPN.</p></div><div className="connection-summary"><div><span className={`status-dot ${secure ? "idle" : "warning"}`} /><strong>{secure ? "Trusted HTTPS origin" : "HTTP origin"}</strong><small>{location.origin}</small></div><span className="status-chip">{secure ? "Protected" : "Not suitable for iPhone PWA"}</span></div>{configured && <div className="availability-card"><Wifi size={20} /><div><strong>Configured provider · {String(configured.provider)}</strong><p>{String(configured.bind)} · Lifecycle commands remain explicit in the local CLI.</p></div></div>}<div className="provider-list">{providers.map((provider) => <article className="setting-card ecosystem-setting" key={String(provider.id)}><div className="setting-leading"><span className="setting-icon"><Globe2 size={17} /></span><span><strong>{String(provider.displayName)}</strong><small>{String(provider.limitation)}</small></span></div><span className={`status-chip ${provider.status === "ready" ? "idle" : provider.status === "operator-managed" ? "warning" : ""}`}>{String(provider.status)}</span></article>)}</div><div className="info-card"><ShieldCheck size={18} /><div><strong>Explicit provider lifecycle</strong><p>Built-in HTTPS, existing VPN/LAN, Tailscale Serve/Funnel, named Cloudflare Tunnel, public IP/DDNS and reverse proxy setup are represented without copying credentials. Run codexpilot connect doctor before any explicit start; Quick Tunnel remains experimental.</p></div></div><p className="screen-footnote">Reachability is reported only after this origin responds. VPN state itself is not measurable from the browser.</p></section>;
}

function SecurityActivityScreen({ onBack }: { onBack: () => void }) {
  const [events, setEvents] = useState<Json[]>([]); const [error, setError] = useState(""); useEffect(() => { void api<Json>("/auth/security-events").then((data) => setEvents(Array.isArray(data.events) ? data.events : [])).catch((caught) => setError(caught instanceof Error ? caught.message : "Security activity unavailable")); }, []);
  return <section className="screen ecosystem-screen"><button className="back-link" onClick={onBack}><ArrowLeft size={16} /> More</button><div className="screen-intro"><div className="intro-kicker"><Shield size={13} /> SECURITY ACTIVITY</div><h1>Quietly accounted for.</h1><p>Bounded metadata about trust changes on this host. Secrets and native conversation data are excluded.</p></div>{error && <ErrorBanner message={error} onRetry={() => setError("")} />}<div className="security-event-list">{events.length ? events.map((event, index) => <article className="security-event" key={`${event.at}-${index}`}><span className="ecosystem-icon"><ShieldCheck size={16} /></span><div><strong>{String(event.event).replace(/_/g, " ")}</strong><small>{new Date(Number(event.at) * 1000).toLocaleString()}{event.deviceId ? ` · device ${shortId(String(event.deviceId))}` : ""}</small></div></article>) : <EmptyState icon={<Shield size={23} />} title="No recent trust events" text="Pairing, revocation and subscription changes will appear here." />}</div></section>;
}

function formatDate(seconds: number) { const value = new Date(Number(seconds) * 1000); return Number.isNaN(value.getTime()) ? "unknown date" : value.toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" }); }
function readHosts(): HostEntry[] { try { const value = JSON.parse(localStorage.getItem("codexpilot-host-directory") || "[]"); return Array.isArray(value) ? value.filter((item) => item && typeof item.url === "string") : []; } catch { return []; } }
function safeHostUrl(value: string): URL | null { try { const parsed = new URL(value.trim()); if (parsed.protocol !== "https:" || parsed.username || parsed.password || parsed.pathname !== "/" || parsed.search || parsed.hash || !parsed.hostname) return null; return parsed; } catch { return null; } }

function PromptLibraryScreen({ focusId, onBack, onOpenPrompt }: { focusId: string; onBack: () => void; onOpenPrompt: (body: string) => void }) {
  const [prompts, setPrompts] = useState<PromptRecord[]>([]); const [query, setQuery] = useState(""); const [busy, setBusy] = useState(true); const [error, setError] = useState(""); const importRef = useRef<HTMLInputElement>(null);
  const load = useCallback(async () => { setBusy(true); try { setPrompts(await api<PromptRecord[]>(`/productivity/prompts${query ? `?q=${encodeURIComponent(query)}` : ""}`)); setError(""); } catch (caught) { setError(caught instanceof Error ? caught.message : "Prompt library unavailable"); } finally { setBusy(false); } }, [query]);
  useEffect(() => { void load(); }, [load]);
  const insert = async (prompt: PromptRecord) => { const variables = [...prompt.body.matchAll(/\{\{\s*([^}]+?)\s*\}\}/g)].map((match) => match[1].trim()).filter((value, index, values) => values.indexOf(value) === index); let body = prompt.body; for (const variable of variables) { const value = window.prompt(`Value for ${variable}`, ""); if (value === null) return; body = body.split(`{{${variable}}}`).join(value).split(`{{ ${variable} }}`).join(value); } await api(`/productivity/prompts/${encodeURIComponent(prompt.id)}/use`, { method: "POST" }).catch(() => undefined); onOpenPrompt(body); };
  const create = async () => { const title = window.prompt("Prompt title"); if (!title?.trim()) return; const body = window.prompt("Prompt body (use {{variable}} for explicit values)"); if (!body?.trim()) return; await api("/productivity/prompts", { method: "POST", body: JSON.stringify({ title: title.trim(), body, favorite: false, tags: [] }) }); void load(); };
  const duplicate = async (prompt: PromptRecord) => { await api(`/productivity/prompts/${encodeURIComponent(prompt.id)}/duplicate`, { method: "POST" }); void load(); };
  const edit = async (prompt: PromptRecord) => { if (prompt.builtin) return; const title = window.prompt("Prompt title", prompt.title); if (!title?.trim()) return; const body = window.prompt("Prompt body", prompt.body); if (!body?.trim()) return; await api(`/productivity/prompts/${encodeURIComponent(prompt.id)}`, { method: "PUT", body: JSON.stringify({ title: title.trim(), body, description: prompt.description, category: prompt.category, tags: prompt.tags || [], favorite: Boolean(prompt.favorite) }) }); void load(); };
  const remove = async (prompt: PromptRecord) => { if (prompt.builtin || !window.confirm(`Delete ${prompt.title}?`)) return; await api(`/productivity/prompts/${encodeURIComponent(prompt.id)}`, { method: "DELETE" }); void load(); };
  const importPrompts = async (file?: File) => { if (!file) return; try { const imported = JSON.parse(await file.text()); const list = Array.isArray(imported) ? imported : [imported]; for (const prompt of list.slice(0, 50)) { if (typeof prompt?.title === "string" && typeof prompt?.body === "string") await api("/productivity/prompts", { method: "POST", body: JSON.stringify({ title: prompt.title, body: prompt.body, description: prompt.description, category: prompt.category, tags: Array.isArray(prompt.tags) ? prompt.tags : [], favorite: Boolean(prompt.favorite) }) }); } void load(); } catch { setError("Prompt import must be a valid JSON list."); } };
  const exportLibrary = () => { const blob = new Blob([JSON.stringify(prompts.map(({ id: _id, builtin: _builtin, lastUsedAt: _used, ...prompt }) => prompt), null, 2)], { type: "application/json" }); const url = URL.createObjectURL(blob); const link = document.createElement("a"); link.href = url; link.download = "codexpilot-prompts.json"; link.click(); URL.revokeObjectURL(url); };
  return <section className="screen productivity-screen"><button className="back-link" onClick={onBack}><ArrowLeft size={16} /> More</button><div className="screen-intro split-intro"><div><div className="intro-kicker"><BookOpen size={13} /> PROMPT LIBRARY</div><h1>Good words, ready.</h1><p>Choose a prompt, resolve its variables, then decide when to send it.</p></div><button className="primary-button compact-button" onClick={() => void create()} aria-label="New prompt"><Plus size={16} /><span>New prompt</span></button></div><div className="productivity-toolbar"><label className="search-box"><Search size={16} /><input value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Search prompts" aria-label="Search prompts" /></label><div className="report-actions"><button className="secondary-button" onClick={exportLibrary}><ArrowUpRight size={15} /> Export</button><button className="secondary-button" onClick={() => importRef.current?.click()}>Import</button><input ref={importRef} hidden type="file" accept="application/json,.json" onChange={(event) => void importPrompts(event.target.files?.[0])} /></div></div>{error && <ErrorBanner message={error} onRetry={() => void load()} />}{busy ? <LoadingRows /> : <div className="prompt-grid">{prompts.map((prompt) => <article className={`prompt-card ${focusId === prompt.id ? "focus" : ""}`} key={prompt.id}><div className="prompt-card-head"><span className="prompt-category">{prompt.category || "Personal"}</span>{prompt.builtin && <span className="subtle-badge">Built in</span>}</div><h2>{prompt.title}</h2><p>{prompt.description || prompt.body}</p>{prompt.tags?.length ? <div className="tag-row">{prompt.tags.map((tag) => <span key={tag}>#{tag}</span>)}</div> : null}<div className="prompt-card-actions"><button className="primary-button" onClick={() => void insert(prompt)}><Send size={15} /> Insert</button><button className="icon-button" onClick={() => void duplicate(prompt)} aria-label={`Duplicate ${prompt.title}`}><Copy size={15} /></button>{!prompt.builtin && <><button className="icon-button" onClick={() => void edit(prompt)} aria-label={`Edit ${prompt.title}`}><Settings size={15} /></button><button className="icon-button" onClick={() => void remove(prompt)} aria-label={`Delete ${prompt.title}`}><X size={15} /></button></>}</div></article>)}</div>}</section>;
}

function WorkflowScreen({ focusId, rows, onBack }: { focusId: string; rows: SessionView[]; onBack: () => void }) {
  const [workflows, setWorkflows] = useState<WorkflowRecord[]>([]); const [executions, setExecutions] = useState<Json[]>([]); const [selected, setSelected] = useState(""); const [error, setError] = useState("");
  const load = useCallback(async () => { try { const [next, running] = await Promise.all([api<WorkflowRecord[]>("/productivity/workflows"), api<Json[]>("/productivity/executions")]); setWorkflows(next); setExecutions(running); if (!selected && next[0]) setSelected(focusId || next[0].id); } catch (caught) { setError(caught instanceof Error ? caught.message : "Workflow store unavailable"); } }, [focusId, selected]);
  useEffect(() => { void load(); }, [load]);
  const active = workflows.find((workflow) => workflow.id === selected); const execution = executions.find((item) => item.workflowId === active?.id && !["completed", "cancelled"].includes(String(item.status))); const start = async () => { if (!active) return; const session = rows[0]; await api(`/productivity/workflows/${encodeURIComponent(active.id)}/executions`, { method: "POST", body: JSON.stringify({ threadId: session?.thread.id, workspace: session?.cwd }) }); void load(); };
  const create = async () => { const name = window.prompt("Workflow name"); if (!name?.trim()) return; const raw = window.prompt("One step per line", "Inspect\nPlan\nVerify"); if (!raw?.trim()) return; await api("/productivity/workflows", { method: "POST", body: JSON.stringify({ name: name.trim(), description: "Personal manual workflow", steps: raw.split("\n").filter(Boolean).map((title) => ({ title: title.trim(), instructions: `Complete: ${title.trim()}`, checkpoint: true })) }) }); void load(); };
  const executeStep = async (index: number) => { if (!execution) return; try { await api(`/productivity/executions/${encodeURIComponent(String(execution.id))}/steps/${index}/execute`, { method: "POST" }); void load(); } catch (caught) { setError(caught instanceof Error ? caught.message : "Native workflow step was refused"); } };
  const checkpoint = async (index: number, status: "completed" | "cancelled") => { if (!execution) return; await api(`/productivity/executions/${encodeURIComponent(String(execution.id))}/steps/${index}`, { method: "PUT", body: JSON.stringify({ status, note: status === "completed" ? "Operator confirmed checkpoint" : "Operator cancelled checkpoint" }) }); void load(); };
  return <section className="screen productivity-screen"><button className="back-link" onClick={onBack}><ArrowLeft size={16} /> More</button><div className="screen-intro split-intro"><div><div className="intro-kicker"><Workflow size={13} /> WORKFLOW BUILDER</div><h1>Thoughtful, step by step.</h1><p>Workflows are durable checklists. Native turns remain explicit and operator-controlled.</p></div><button className="primary-button compact-button" onClick={() => void create()} aria-label="New workflow"><Plus size={15} /><span>New workflow</span></button></div>{error && <ErrorBanner message={error} onRetry={() => void load()} />}<div className="workflow-layout"><div className="workflow-list">{workflows.map((workflow) => <button className={`workflow-list-item ${selected === workflow.id ? "selected" : ""}`} key={workflow.id} onClick={() => setSelected(workflow.id)}><Workflow size={17} /><span><strong>{workflow.name}</strong><small>{workflow.steps.length} steps · {workflow.builtin ? "Built in" : "Personal"}</small></span></button>)}</div>{active && <article className="workflow-detail"><div className="section-heading"><div><span className="prompt-category">WORKFLOW</span><h2>{active.name}</h2></div>{execution ? <span className="subtle-badge">{execution.status}</span> : <button className="primary-button compact-button" onClick={() => void start()}><Plus size={15} /><span>Start execution</span></button>}</div><p className="muted">{active.description}</p><div className="workflow-steps">{active.steps.map((step, index) => { const current = Number(execution?.currentStep ?? -1) === index; const blocked = Boolean(execution) && !current; return <div className={`workflow-step ${current ? "current" : ""}`} key={step.id}><span className="step-number">{index + 1}</span><span><strong>{step.title}</strong><small>{step.instructions}</small></span>{execution && current && execution.status === "running" ? <span className="subtle-badge">Waiting for native event</span> : execution && current && ["awaiting-operator", "completed"].includes(String(execution.status)) ? <><button className="secondary-button" onClick={() => void checkpoint(index, "completed")}>Confirm</button><button className="icon-button" onClick={() => void checkpoint(index, "cancelled")} aria-label="Cancel checkpoint"><X size={15} /></button></> : <button className="secondary-button" disabled={blocked || !execution} onClick={() => void executeStep(index)}>Execute</button>}</div>; })}</div></article>}</div>{executions.length > 0 && <div className="execution-strip"><strong>Recent executions</strong>{executions.slice(0, 4).map((item) => <span key={item.id}>{item.snapshot?.name || item.workflowId} · {item.status}</span>)}</div>}<p className="screen-footnote"><ShieldCheck size={14} /> Every native step is explicit, exact-thread bound, durable and never automatically retried.</p></section>;
}

function GithubScreen({ rows, onBack }: { rows: SessionView[]; onBack: () => void }) {
  const [selected, setSelected] = useState(rows[0] ? String(rows[0].thread.id) : ""); const [data, setData] = useState<Json | null>(null); const [error, setError] = useState(""); const load = async () => { if (!selected) return; try { setData(await api<Json>(`/productivity/github?thread=${encodeURIComponent(selected)}`)); setError(""); } catch (caught) { setError(caught instanceof Error ? caught.message : "GitHub metadata unavailable"); } }; useEffect(() => { void load(); }, [selected]);
  return <section className="screen productivity-screen"><button className="back-link" onClick={onBack}><ArrowLeft size={16} /> More</button><div className="screen-intro"><div className="intro-kicker"><GitBranch size={13} /> GITHUB CENTER</div><h1>See the shape of the work.</h1><p>Read-only metadata from the verified workspace remote. No pushes, merges, or arbitrary CLI.</p></div><label className="search-box session-picker"><GitBranch size={16} /><select value={selected} onChange={(event) => setSelected(event.target.value)}><option value="">Choose a session</option>{rows.map((row) => <option key={String(row.thread.id)} value={String(row.thread.id)}>{titleFor(row.thread)} · {workspaceName(row.cwd)}</option>)}</select></label>{error && <ErrorBanner message={error} onRetry={() => void load()} />}{data && <div className="github-card">{data.available ? <><div className="github-identity"><GitBranch size={22} /><div><strong>{data.repository?.fullName}</strong><small>{data.repository?.url}</small></div></div><div className="github-stats"><span><small>Branch</small><strong>{data.branch || "Detached"}</strong></span><span><small>CLI</small><strong>{data.githubCli ? "Authenticated" : "Not available"}</strong></span><span><small>Mode</small><strong>Read only</strong></span></div><pre>{String(data.status || "Clean status unavailable")}</pre><div className="github-columns"><GithubList title="Pull requests" items={data.pullRequests} label={(item) => `#${item.number} ${item.title}`} detail={(item) => `${item.state}${item.isDraft ? " · draft" : ""} · ${item.reviewDecision || "review status unavailable"}`} /><GithubList title="CI runs" items={data.checks} label={(item) => item.workflowName || item.name || "Workflow run"} detail={(item) => `${item.status || "unknown"}${item.conclusion ? ` · ${item.conclusion}` : ""}`} /><GithubList title="Open issues" items={data.issues} label={(item) => `#${item.number} ${item.title}`} detail={(item) => item.state || "unknown"} /></div>{data.release && <p className="muted">Latest release: {data.release.name || data.release.tagName}</p>}<p className="muted">{data.message}</p></> : <EmptyState icon={<GitBranch size={22} />} title="No verified GitHub remote" text={String(data.reason || "This workspace is not connected to GitHub.")} />}</div>}</section>;
}

function GithubList({ title, items, label, detail }: { title: string; items: unknown; label: (item: Json) => string; detail: (item: Json) => string }) { const rows = Array.isArray(items) ? items as Json[] : []; return <section className="github-list"><div className="section-heading"><h2>{title}</h2><span className="inbox-count">{rows.length}</span></div>{rows.length ? rows.slice(0, 6).map((item, index) => <a key={`${String(item.number || item.databaseId || index)}`} href={typeof item.url === "string" && item.url.startsWith("https://github.com/") ? item.url : undefined} target="_blank" rel="noreferrer"><strong>{label(item)}</strong><small>{detail(item)}</small></a>) : <p className="muted">No data reported.</p>}</section>; }

function capabilitySummary(capabilities: Json | undefined) {
  if (!capabilities) return "Capabilities available after handshake";
  const labels: Record<string, string> = { streaming: "streaming", tools: "tools", permissions: "permissions", cancellation: "cancel", models: "models", commands: "commands", resume: "resume" };
  const supported = Object.entries(labels).filter(([key]) => ["VERIFIED", "EXPERIMENTAL"].includes(String(capabilities[key]))).map(([, label]) => label);
  return supported.length ? supported.join(" · ") : "No negotiated capabilities yet";
}

function AgentMonitorScreen({ rows, onBack, onOpenUnified }: { rows: SessionView[]; onBack: () => void; onOpenUnified: (session: SessionRef) => void }) {
  const [selected, setSelected] = useState(rows[0] ? String(rows[0].thread.id) : "");
  const [data, setData] = useState<Json | null>(null);
  const [native, setNative] = useState<Json | null>(null);
  const [cwd, setCwd] = useState(rows[0]?.cwd || "");
  const [managedIdentity, setManagedIdentity] = useState<Json | null>(null);
  const [selectedInstance, setSelectedInstance] = useState("");
  const [busy, setBusy] = useState(false);
  const [runtimeError, setRuntimeError] = useState("");

  const refresh = useCallback(() => {
    void api<Json>("/agents").then(setData).catch(() => setData(null));
  }, []);
  useEffect(() => { refresh(); }, [refresh]);
  useEffect(() => { if (selected) void api<Json>(`/productivity/agents?thread=${encodeURIComponent(selected)}`).then(setNative).catch(() => setNative(null)); }, [selected]);
  const providers = Array.isArray(data?.providers) ? data.providers as Json[] : [];
  const runtimeProviders = Array.isArray((data?.runtime as Json | undefined)?.providers) ? (data?.runtime as Json).providers as Json[] : [];
  const agents = Array.isArray(native?.agents) ? native.agents as Json[] : [];
  const runtime = data?.runtime as Json | undefined;
  const configured = runtime?.configured === true;
  useEffect(() => {
    if (!selectedInstance && runtimeProviders[0]?.instance?.instanceId) setSelectedInstance(String(runtimeProviders[0].instance.instanceId));
  }, [runtimeProviders, selectedInstance]);
  const launch = async () => {
    if (!cwd || !selectedInstance) return;
    setBusy(true); setRuntimeError("");
    try {
      const selectedProvider = runtimeProviders.find((item) => String(item.instance?.instanceId) === selectedInstance);
      const session = await api<Json>("/v2/sessions", { method: "POST", body: JSON.stringify({ instanceId: selectedInstance, workspace: cwd, clientRequestId: crypto.randomUUID() }) });
      const providerId = String(session.providerId || selectedProvider?.provider?.providerId || "custom-acp");
      const nativeSessionId = String(session.nativeSessionId || "");
      const internalSessionId = String(session.id || "");
      if (!nativeSessionId || !internalSessionId) throw new Error("The managed agent returned no session identity");
      setManagedIdentity({ providerId, instanceId: session.instanceId, nativeSessionId, universalSessionId: internalSessionId });
      onOpenUnified({ key: sessionKey("acp", providerId, String(session.instanceId), nativeSessionId), source: "acp", providerId, instanceId: String(session.instanceId), nativeSessionId, internalSessionId, workspace: cwd, title: session.title, state: session.state });
      refresh();
    }
    catch (caught) { setRuntimeError(caught instanceof Error ? caught.message : "Could not launch managed agent"); }
    finally { setBusy(false); }
  };
  return <section className="screen productivity-screen">
    <button className="back-link" data-testid="more-back" onClick={onBack}><ArrowLeft size={16} /> More</button>
    <div className="screen-intro"><div className="intro-kicker"><Bot size={13} /> AGENT MONITOR</div><h1>One workspace for every agent.</h1><p>Native Codex remains on its verified v1 path. Managed agents report only the capabilities negotiated by their own ACP runtime.</p></div>
    <div className="provider-list">{providers.map((provider) => <article className="setting-card ecosystem-setting" key={String(provider.providerId)}><div className="setting-leading"><span className="setting-icon"><Bot size={17} /></span><span><strong>{String(provider.displayName)}</strong><small>{String(provider.protocol)} · {String(provider.version)} · {String(provider.availabilityStatus || "unknown")}</small></span></div><div className="agent-card-detail"><span className={`status-chip ${provider.status === "VERIFIED" ? "idle" : "warning"}`}>{String(provider.evidence || provider.status)}</span><small>{capabilitySummary(provider.capabilities)}</small>{provider.authentication && <small>Auth: {String(provider.authentication)}</small>}{provider.limitation && <small>{String(provider.limitation)}</small>}</div></article>)}</div>
    {configured ? <div className="availability-card managed-agent-card"><Bot size={22} /><div><strong>{managedIdentity ? `Managed ${String(runtimeProviders.find((item) => String(item.instance?.instanceId) === String(managedIdentity.instanceId))?.provider?.displayName || "ACP")} session active` : "Managed ACP runtime ready"}</strong><p>{managedIdentity ? `${managedIdentity.providerId} · ${managedIdentity.instanceId} · ${managedIdentity.nativeSessionId}` : "Choose a configured instance and launch a disposable session from an approved workspace."}</p><div className="inline-actions"><select aria-label="Managed agent instance" value={selectedInstance} onChange={(event) => setSelectedInstance(event.target.value)}><option value="">Choose an agent instance</option>{runtimeProviders.map((item) => <option key={String(item.instance?.instanceId)} value={String(item.instance?.instanceId)}>{String(item.provider?.displayName || item.instance?.instanceId)} · {String(item.instance?.instanceId)}</option>)}</select><input aria-label="Managed agent working directory" value={cwd} onChange={(event) => setCwd(event.target.value)} placeholder="Absolute approved working directory" /><button className="primary-button" disabled={busy || !cwd || !selectedInstance} onClick={launch}>{busy ? "Launching…" : "Launch session"}</button></div>{runtimeError && <p className="error-copy">{runtimeError}</p>}</div></div> : <div className="availability-card"><Bot size={22} /><div><strong>Managed ACP runtime is not configured</strong><p>Configure an allow-listed local adapter with CODEXPILOT_ACP_EXECUTABLE before launching a managed session.</p></div></div>}
    <label className="search-box session-picker"><Bot size={16} /><select value={selected} onChange={(event) => setSelected(event.target.value)}><option value="">Choose a native session</option>{rows.map((row) => <option key={String(row.thread.id)} value={String(row.thread.id)}>{titleFor(row.thread)}</option>)}</select></label>
    <div className="availability-card"><Bot size={22} /><div><strong>{native?.supported ? `${agents.length} native agent records` : "Native hierarchy unavailable"}</strong><p>{native?.controls?.reason || native?.reason || "Codex 0.173.0 exposes no stable hierarchy control surface; no relationships are fabricated."}</p></div></div>{agents.length > 0 && <div className="activity-list">{agents.map((agent, index) => <article className="activity-event" key={String(agent.id || index)}><strong>{agent.type || "Agent record"}</strong><small>{agent.agentRole || agent.kind || agent.status || "Native metadata"} · {agent.agentThreadId || agent.threadId || agent.senderThreadId || "identity unavailable"}</small></article>)}</div>}
  </section>;
}

function FavoritesScreen({ rows, onOpen, onBack }: { rows: SessionView[]; onOpen: (id: string) => void; onBack: () => void }) { const [prefs, setPrefs] = useState<Json>({ pinnedSessions: [], favoriteWorkspaces: [] }); const load = useCallback(() => { void api<Json>("/productivity/preferences").then(setPrefs).catch(() => undefined); }, []); useEffect(load, [load]); const toggle = async (kind: string, value: string, active: boolean) => { await api(`/productivity/preferences/${kind}/${encodeURIComponent(value)}`, { method: active ? "DELETE" : "PUT", body: JSON.stringify({ pinned: !active }) }); load(); }; const pinned = new Set((prefs.pinnedSessions || []) as string[]); const favorite = new Set((prefs.favoriteWorkspaces || []) as string[]); return <section className="screen productivity-screen"><button className="back-link" onClick={onBack}><ArrowLeft size={16} /> More</button><div className="screen-intro"><div className="intro-kicker"><Pin size={13} /> YOUR SHORTCUTS</div><h1>Close at hand.</h1><p>Local favorites help you return quickly without modifying native Codex history.</p></div><div className="shortcut-list">{rows.map((row) => { const id = String(row.thread.id); const isPinned = pinned.has(id); const isFavorite = favorite.has(row.cwd); return <article className="shortcut-row" key={id}><button onClick={() => onOpen(id)}><MessageCircle size={16} /><span><strong>{titleFor(row.thread)}</strong><small>{workspaceName(row.cwd)}</small></span></button><button className={isPinned ? "selected icon-button" : "icon-button"} onClick={() => void toggle("session", id, isPinned)} aria-label="Pin session"><Pin size={15} /></button><button className={isFavorite ? "selected icon-button" : "icon-button"} onClick={() => void toggle("workspace", row.cwd, isFavorite)} aria-label="Favorite workspace"><Folder size={15} /></button></article>; })}</div></section>; }

function ActivityScreen({ rows, managedSessions, onOpen, onOpenUnified }: { rows: SessionView[]; managedSessions: SessionRef[]; onOpen: (id: string) => void; onOpenUnified: (session: SessionRef) => void }) {
  return <section className="screen activity-screen"><NotificationInbox onOpen={onOpen} /><ApprovalInbox onOpen={onOpen} /><ActivityOverview rows={rows} onOpen={onOpen} />{managedSessions.length > 0 && <section className="home-section"><SectionHeading title="Managed activity" /><div className="recent-list">{managedSessions.map((session) => <button className="session-row-card" key={session.key} onClick={() => onOpenUnified(session)}><span className="session-row-icon"><Bot size={16} /></span><span className="session-row-copy"><strong>{session.title || session.displayName || session.providerId}</strong><small>{session.workspace} · {session.state || "stored"}</small></span><ChevronRight size={17} /></button>)}</div></section>}</section>;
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
  return <div className="activity-overview"><div className="screen-intro"><div className="intro-kicker"><ActivityIcon size={13} /> LIVE PULSE</div><h1>What’s happening.</h1><p>A simple view of the sessions that are moving, waiting, or need a second look.</p></div><div className="activity-summary"><div><span className="summary-number">{inMotion.length}</span><span>in motion</span></div><div><span className="summary-number">{attention.length}</span><span>need you</span></div><div><span className="summary-number">{rows.length}</span><span>total</span></div></div>{attention.length > 0 && <section className="activity-section"><SectionHeading title="Needs attention" /><div className="activity-list">{attention.map((row) => <ActivitySession key={String(row.thread.id)} row={row} onOpen={onOpen} />)}</div></section>}{inMotion.length > 0 && <section className="activity-section"><SectionHeading title="In motion" /><div className="activity-list">{inMotion.map((row) => <ActivitySession key={String(row.thread.id)} row={row} onOpen={onOpen} />)}</div></section>}<section className="activity-section"><SectionHeading title="Recent activity" /><div className="activity-list">{recent.length ? recent.map((row) => <ActivitySession key={String(row.thread.id)} row={row} onOpen={onOpen} />) : <EmptyState icon={<ActivityIcon size={23} />} title="Nothing to report" text="Your session activity will appear here." />}</div></section></div>;
}
function ActivitySession({ row, onOpen }: { row: SessionView; onOpen: (id: string) => void }) { const status = statusFor(row.thread); return <button className="activity-session" onClick={() => onOpen(String(row.thread.id))}><span className={`activity-session-icon ${status}`}><StatusDot status={status} /></span><span className="activity-session-copy"><strong>{titleFor(row.thread)}</strong><small>{workspaceName(row.cwd)} · {statusDescription(status)}</small></span><span className="activity-session-time">{latestActivity(row.thread)}</span><ChevronRight size={17} /></button>; }

function SettingsScreen({ theme, onTheme, paired, onRevoke }: { theme: "dark" | "light"; onTheme: (theme: "dark" | "light") => void; paired: boolean; onRevoke: () => void }) {
  const standalone = window.matchMedia?.("(display-mode: standalone)").matches || (window.navigator as Navigator & { standalone?: boolean }).standalone;
  return <section className="screen settings-screen"><div className="screen-intro"><div className="intro-kicker"><Settings size={13} /> YOUR PILOT</div><h1>Make it yours.</h1><p>A few quiet settings for a calmer way to work.</p></div><div className="settings-group"><p className="settings-label">APPEARANCE</p><div className="setting-card theme-setting"><div className="setting-leading"><span className="setting-icon"><Moon size={17} /></span><span><strong>Theme</strong><small>Choose how Pilot looks on this device.</small></span></div><div className="theme-toggle"><button className={theme === "dark" ? "selected" : ""} onClick={() => onTheme("dark")}><Moon size={14} /> Dark</button><button className={theme === "light" ? "selected" : ""} onClick={() => onTheme("light")}><Sun size={14} /> Light</button></div></div></div><div className="settings-group"><p className="settings-label">CONNECTION</p><div className="setting-card"><div className="setting-leading"><span className="setting-icon success"><Wifi size={17} /></span><span><strong>Private workstation</strong><small>{paired ? "Connected and paired" : "Pairing required"}</small></span></div><span className="setting-value success-text">{paired ? "Secure" : "Offline"}</span></div><div className="setting-card"><div className="setting-leading"><span className="setting-icon"><ShieldCheck size={17} /></span><span><strong>Native Codex controls</strong><small>Approvals and sandbox policy stay with Codex.</small></span></div><span className="setting-value">Protected</span></div></div><div className="settings-group"><p className="settings-label">ON YOUR IPHONE</p><div className="install-card"><span className="install-icon"><Sparkles size={18} /></span><div><strong>{standalone ? "Pilot is on your Home Screen" : "Make Pilot feel at home"}</strong><p>{standalone ? "You are using the installed app experience." : "In Safari, tap Share, then Add to Home Screen for a focused full-screen experience."}</p></div></div></div><div className="settings-group danger-group"><p className="settings-label">DEVICE ACCESS</p><div className="setting-card danger-card"><div className="setting-leading"><span className="setting-icon danger"><WifiOff size={17} /></span><span><strong>Revoke this device</strong><small>Ends this device’s access. Pairing again requires a new local code.</small></span></div><button className="danger-button" onClick={onRevoke}>Revoke</button></div></div><p className="settings-footer">CodexPilot v{APP_VERSION} · private, local, and built for your workflow.</p></section>;
}

function SessionFacts({ thread }: { thread: Json }) { const model = thread.model || thread.modelName || thread.modelProvider; const reasoning = thread.reasoningEffort || thread.reasoning?.effort; const usage = thread.tokenUsage || thread.usage; const tokens = usage && (usage.totalTokens ?? usage.total ?? (usage.inputTokens || usage.outputTokens)); const facts = [model && `Model ${model}`, reasoning && `Reasoning ${reasoning}`, tokens && `${tokens.toLocaleString?.() || tokens} tokens`].filter(Boolean); return facts.length ? <div className="session-facts">{facts.map((fact) => <span key={String(fact)}>{fact}</span>)}</div> : null; }

function threadTokenUsage(thread: Json): Json | null {
  const usage = thread.tokenUsage || thread.usage;
  return usage && typeof usage === "object" ? usage as Json : null;
}

function ContextMeter({ thread, usage }: { thread: Json; usage: Json | null }) {
  const model = String(thread.model || thread.modelName || "Native model");
  const contextWindow = Number(usage?.modelContextWindow || thread.contextWindow || thread.modelContextWindow || 0);
  const contextValue = usage?.contextUsage?.usedTokens ?? usage?.contextUsage?.tokens ?? thread.contextUsage?.usedTokens ?? thread.contextUsage?.tokens ?? thread.context?.usedTokens;
  const contextUsed = contextValue === undefined || contextValue === null ? null : Number(contextValue);
  const lastTurn = Number(usage?.last?.totalTokens || 0);
  const percent = contextWindow > 0 && contextUsed !== null && Number.isFinite(contextUsed) && contextUsed >= 0 ? Math.min(100, Math.max(0, contextUsed / contextWindow * 100)) : null;
  return <div className="context-meter" aria-label="Context usage"><div className="context-meter-copy"><span><Gauge size={13} /> Context</span><small>{model}{lastTurn ? ` · last turn ${formatCompact(lastTurn)}` : ""}</small></div>{percent === null ? <span className="context-meter-unavailable">Native context usage unavailable</span> : <><div className="context-meter-track"><span style={{ width: `${percent}%` }} /></div><strong>{Math.round(percent)}%</strong></>}</div>;
}

function Conversation({ session, commands, onBack, onToast, onRefresh }: { session: SessionView; commands: NativeCommand[]; onBack: () => void; onToast: (message: string) => void; onRefresh: () => void }) {
  const [history, setHistory] = useState<any[]>([]); const [loading, setLoading] = useState(true); const [error, setError] = useState(""); const [live, setLive] = useState<StatusKind>(); const [activeTurn, setActiveTurn] = useState(""); const [stream, setStream] = useState(""); const [tokenUsage, setTokenUsage] = useState<Json | null>(threadTokenUsage(session.thread)); const [activities, setActivities] = useState<Json[]>([]); const [approvals, setApprovals] = useState<ApprovalRequest[]>([]); const [composer, setComposer] = useState(""); const [attachments, setAttachments] = useState<DraftAttachment[]>([]); const [sending, setSending] = useState(false); const [resuming, setResuming] = useState(false); const [approvalBusy, setApprovalBusy] = useState(""); const [showJump, setShowJump] = useState(false); const [paletteOpen, setPaletteOpen] = useState(false); const [commandQuery, setCommandQuery] = useState(""); const [action, setAction] = useState<NativeCommand | null>(null);
  const endRef = useRef<HTMLDivElement>(null); const fileInputRef = useRef<HTMLInputElement>(null); const attachmentsRef = useRef<DraftAttachment[]>([]); const shouldStick = useRef(true); const thread = session.thread; const threadId = String(thread.id); const messages = useMemo(() => historyMessages(history), [history]); const state = statusFor(thread, live); attachmentsRef.current = attachments;
  useEffect(() => { const handler = (event: Event) => { const detail = (event as CustomEvent<string>).detail; if (typeof detail === "string" && detail.trim()) setComposer((current) => current ? `${current}\n\n${detail}` : detail); }; window.addEventListener("codexpilot:insert-composer", handler); return () => window.removeEventListener("codexpilot:insert-composer", handler); }, []);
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
      {!session.loadedOnDaemon ? <div className="locked-composer"><Archive size={17} /><span><strong>Stored history</strong> Read-only until you explicitly resume this exact session.</span><button className="primary-button" onClick={() => void resume()} disabled={resuming}>{resuming ? <LoaderCircle className="spin" size={16} /> : <Zap size={16} />} Resume exact session</button></div> : <form className="composer-wrap" onSubmit={submit}>{paletteOpen && <CommandPalette commands={commands.filter((command) => command.availableDuringTask || state !== "running")} query={commandQuery} onQuery={(value) => { setCommandQuery(value); setComposer(value ? `/${value}` : "/"); }} onSelect={(command) => { setPaletteOpen(false); setCommandQuery(""); setComposer(""); setAction(command); }} onClose={() => { setPaletteOpen(false); setCommandQuery(""); }} />}<div className="attachment-chips">{attachments.map((attachment, index) => <span className="attachment-chip" key={`${attachment.file.name}-${index}`}><img src={attachment.url} alt="" /><span>{attachment.file.name}</span><button type="button" onClick={() => removeAttachment(index)} aria-label={`Remove ${attachment.file.name}`}><X size={13} /></button></span>)}</div><input ref={fileInputRef} type="file" accept="image/jpeg,image/png,image/gif,image/webp" multiple hidden onChange={selectFiles} /><div className="composer"><textarea value={composer} onChange={(event) => { const value = event.target.value; setComposer(value); const commandMode = value.startsWith("/") && !value.includes(" "); setPaletteOpen(commandMode); setCommandQuery(commandMode ? value.slice(1) : ""); }} onFocus={(event) => { const target = event.currentTarget; window.setTimeout(() => target.scrollIntoView({ block: "nearest", inline: "nearest" }), 50); }} placeholder={state === "running" ? "Steer the active turn…" : "Ask Codex anything…"} rows={1} onKeyDown={(event) => { if (event.key === "Escape") { setPaletteOpen(false); return; } if (event.key === "Enter" && !event.shiftKey) { event.preventDefault(); void submit(event); } }} /><div className="composer-foot"><button type="button" className="command-button" onClick={() => fileInputRef.current?.click()} disabled={state === "running" || state === "approval" || sending}><Paperclip size={14} /> Attach</button><button type="button" className="command-button" onClick={() => { setPaletteOpen((value) => !value); setCommandQuery(""); setComposer("/"); }}><CommandIcon size={14} /> Commands</button><div>{state === "running" || state === "approval" ? <button type="button" className="stop-button" onClick={stop} disabled={!activeTurn || sending}><Square size={12} fill="currentColor" /> Interrupt</button> : <span className="composer-hint">Enter to send · Shift + Enter for a new line</span>}<button className="send-button" type="submit" disabled={(!composer.trim() && !attachments.length) || sending || state === "approval" || paletteOpen}>{sending ? <LoaderCircle className="spin" size={17} /> : <Send size={17} />}</button></div></div></div></form>}<div className="chat-footnote"><span><ShieldCheck size={14} /> Native policy unchanged · uncertain writes are never retried</span><button onClick={onRefresh}><RefreshCw size={13} /> Refresh</button></div>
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

function NewSession({ nativeUnavailable, onClose, onCreated }: { nativeUnavailable: boolean; onClose: () => void; onCreated: (created: { id: string; source: "codex" | "acp"; session?: SessionRef }) => void }) {
  const [instanceId, setInstanceId] = useState("local-daemon");
  const [agents, setAgents] = useState<Json[]>([]);
  const [cwd, setCwd] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    void api<Json>("/v2/agents").then((data) => setAgents(Array.isArray(data.runtime?.providers) ? data.runtime.providers : [])).catch(() => setAgents([]));
  }, []);
  const selected = agents.find((agent) => String(agent.instance?.instanceId) === instanceId);
  const roots = Array.isArray(selected?.workspaceRoots) ? selected.workspaceRoots.map(String) : [];
  useEffect(() => { if (instanceId !== "local-daemon" && roots.length && !roots.includes(cwd)) setCwd(roots[0]); }, [cwd, instanceId, roots]);
  const submit = async (event: FormEvent) => {
    event.preventDefault(); setBusy(true); setError("");
    try {
      if (instanceId === "local-daemon") {
        const data = await api<Json>("/sessions", { method: "POST", body: JSON.stringify({ cwd: cwd.trim() || null }) });
        if (data.id) onCreated({ id: String(data.id), source: "codex" }); else throw new Error("The daemon returned no session id");
      } else {
        if (!cwd.trim() || !roots.includes(cwd.trim())) throw new Error("Choose one of the approved workspace roots.");
        const data = await api<Json>("/v2/sessions", { method: "POST", body: JSON.stringify({ instanceId, workspace: cwd.trim(), clientRequestId: crypto.randomUUID() }) });
        const internalId = String(data.id || ""); const nativeId = String(data.nativeSessionId || "");
        if (!internalId || !nativeId) throw new Error("The managed agent returned no session identity");
        const providerId = String(data.providerId || selected?.provider?.providerId || "custom-acp");
        const session: SessionRef = { key: sessionKey("acp", providerId, instanceId, nativeId), source: "acp", providerId, displayName: String(data.displayName || selected?.provider?.displayName || selected?.displayName || providerId), instanceId, nativeSessionId: nativeId, internalSessionId: internalId, workspace: cwd.trim(), title: data.title, state: data.state };
        onCreated({ id: internalId, source: "acp", session });
      }
    } catch (caught) { setError(caught instanceof Error ? caught.message : "Could not create session"); } finally { setBusy(false); }
  };
  return <div className="modal-backdrop" role="presentation" onMouseDown={(event) => { if (event.currentTarget === event.target) onClose(); }}><div className="modal-card" role="dialog" aria-modal="true" aria-labelledby="new-session-title"><button className="modal-close icon-button" onClick={onClose} aria-label="Close"><X size={18} /></button><div className="modal-mark"><BrandMark /></div><p className="eyebrow">NEW CONVERSATION</p><h2 id="new-session-title">Choose an agent and workspace</h2><p className="muted">Select a configured agent instance, then choose a host-approved workspace. Native Codex keeps its existing v1 session behavior.</p><label htmlFor="agent-instance">Agent instance</label><div id="agent-instance"><AgentPicker value={instanceId === "local-daemon" ? "" : instanceId} onChange={setInstanceId} /></div><button type="button" className={`secondary-button ${instanceId === "local-daemon" ? "selected" : ""}`} onClick={() => !nativeUnavailable && setInstanceId("local-daemon")} disabled={nativeUnavailable} title={nativeUnavailable ? "Codex is unavailable" : undefined}>Native Codex{nativeUnavailable ? " · unavailable" : ""}</button>{nativeUnavailable && <small className="field-help">Native Codex is not connected. Choose a managed agent instance.</small>}<form onSubmit={submit}><label htmlFor="cwd">Approved workspace path</label>{instanceId !== "local-daemon" && roots.length ? <select id="cwd" value={cwd} onChange={(event) => setCwd(event.target.value)}><option value="">Choose an approved workspace</option>{roots.map((root) => <option key={root} value={root}>{root}</option>)}</select> : <input id="cwd" value={cwd} onChange={(event) => setCwd(event.target.value)} placeholder="/home/you/project" autoFocus />}{error && <p className="form-error"><CircleAlert size={15} /> {error}</p>}<div className="modal-actions"><button type="button" className="secondary-button" onClick={onClose}>Cancel</button><button type="submit" className="primary-button" disabled={busy || (instanceId === "local-daemon" && nativeUnavailable) || (instanceId !== "local-daemon" && (!cwd || !roots.includes(cwd)))}>{busy ? <LoaderCircle className="spin" size={16} /> : <Plus size={16} />} Create session</button></div></form></div></div>;
}

export default App;
