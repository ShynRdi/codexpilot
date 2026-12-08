import { useEffect, useMemo, useState } from "react";
import { controllerFor, SessionController } from "../lib/sessionControllers";
import { ConversationMessage, SessionRef } from "../lib/sessionTypes";

export function useSessionConversation(ref: SessionRef | null) {
  const controller = useMemo<SessionController | null>(() => ref ? controllerFor(ref) : null, [ref]);
  const [messages, setMessages] = useState<ConversationMessage[]>([]);
  const [capabilities, setCapabilities] = useState<Record<string, unknown>>({});
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [activeTurn, setActiveTurn] = useState("");
  useEffect(() => {
    if (!controller) return;
    let disposed = false;
    setLoading(true); setError("");
    void controller.load().then((result) => { if (!disposed) { setMessages(result.messages); setCapabilities(result.capabilities); } }).catch((caught) => { if (!disposed) setError(caught instanceof Error ? caught.message : "Conversation unavailable"); }).finally(() => { if (!disposed) setLoading(false); });
    const unsubscribe = controller.subscribe((event) => {
      if (event.kind === "message.delta") {
        const id = String(event.payload?.messageId || "streaming-assistant");
        const text = String(event.payload?.text || event.payload?.content?.text || "");
        setMessages((current) => { const found = current.find((item) => item.id === id); if (found) return current.map((item) => item.id === id ? { ...item, text: item.text + text, state: "streaming" } : item); return [...current, { id, role: "assistant", text, state: "streaming" }]; });
      }
      if (event.kind === "turn.started") setActiveTurn(String(event.turnId || ""));
      if (["turn.completed", "turn.failed", "turn.cancelled", "turn.unknown"].includes(String(event.kind))) setActiveTurn("");
    }, () => setError("Live conversation stream disconnected"));
    return () => { disposed = true; unsubscribe(); };
  }, [controller]);
  const send = async (text: string) => { if (!controller) throw new Error("No session selected"); const result = await controller.send(text); setActiveTurn(String(result.id || result.turnId || "")); return result; };
  const cancel = async () => { if (controller && activeTurn) await controller.cancel(activeTurn); };
  return { messages, capabilities, loading, error, activeTurn, send, cancel, controller };
}

