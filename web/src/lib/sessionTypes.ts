export type SessionSource = "codex" | "acp";

export type SessionRef = {
  key: string;
  source: SessionSource;
  providerId: string;
  instanceId: string;
  nativeSessionId: string;
  internalSessionId?: string;
  workspace: string;
  title?: string;
  state?: string;
};

export type ConversationMessage = {
  id: string;
  role: "user" | "assistant" | "tool";
  text: string;
  state?: "streaming" | "complete" | "unknown";
};

export type SessionCapabilities = Record<string, unknown>;

export function sessionKey(source: SessionSource, providerId: string, instanceId: string, nativeSessionId: string) {
  return JSON.stringify([source, providerId, instanceId, nativeSessionId]);
}

