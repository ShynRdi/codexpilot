export type Json = Record<string, unknown>;

export type SessionSource = "codex" | "acp";

export type SessionRef = {
  key: string;
  source: SessionSource;
  providerId: string;
  instanceId: string;
  nativeSessionId: string;
  internalSessionId?: string;
  displayName?: string;
  workspace: string;
  title?: string;
  state?: string;
};

export type ConversationMessage = {
  id: string;
  role: "user" | "assistant" | "tool";
  text: string;
  state?: "streaming" | "complete" | "unknown";
  clientRequestId?: string;
  toolCallId?: string;
};

export type SessionCapabilities = Record<string, unknown>;

export type ConnectionState = "connecting" | "connected" | "reconnecting" | "disconnected" | "unavailable";
export type SubmissionState = "idle" | "submitting" | "reconciling";
export type PermissionState = "pending" | "submitting" | "resolved" | "failed" | "unknown" | "expired";
export type ToolState = "started" | "updated" | "completed" | "failed" | "unknown";

export type PermissionOption = { optionId: string; label: string; description?: string };

export type PendingPermission = {
  id: string;
  sessionId?: string;
  turnId?: string;
  runtimeGeneration?: string;
  requestId?: string | number;
  agent?: string;
  action?: string;
  toolCall?: Json;
  options: PermissionOption[];
  expiresAt?: number;
  state: PermissionState;
  error?: string;
};

export type ToolActivity = { id: string; title: string; state: ToolState; detail?: string; payload?: Json };

export type ConversationEvent = {
  schemaVersion?: number;
  sessionId?: string;
  turnId?: string | null;
  sequence?: number;
  kind: string;
  timestamp?: number;
  payload?: Json;
};

export type ConversationSnapshot = {
  session?: Json;
  messages: ConversationMessage[];
  activeTurn?: Json | null;
  latestTurn?: Json | null;
  pendingPermissions: PendingPermission[];
  capabilities: SessionCapabilities;
  lastEventSequence: number;
  runtimeAvailable?: boolean;
  olderCursor?: string | null;
  hasOlder: boolean;
};

export type ConversationState = {
  messageById: Record<string, ConversationMessage>;
  messageOrder: string[];
  activeTurnId: string;
  activeTurn?: Json;
  latestTurn?: Json;
  pendingPermissions: Record<string, PendingPermission>;
  toolActivity: Record<string, ToolActivity>;
  toolOrder: string[];
  capabilities: SessionCapabilities;
  lastSequence: number;
  connection: ConnectionState;
  pagination: { cursor?: string; loadingOlder: boolean; hasOlder: boolean };
  submission: SubmissionState;
  loading: boolean;
  error: string;
  notice: string;
  resumeAvailable: boolean;
  sessionState?: string;
  runtimeAvailable?: boolean;
};

export function sessionKey(source: SessionSource, providerId: string, instanceId: string, nativeSessionId: string) {
  return JSON.stringify([source, providerId, instanceId, nativeSessionId]);
}

