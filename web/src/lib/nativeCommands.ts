export type CommandSupport = "nativeRpc" | "clientSide" | "requiresVerifiedIntegration" | "unsupported" | "unsafe";

export type NativeCommand = {
  name: string;
  aliases: string[];
  description: string;
  category: string;
  support: CommandSupport;
  requiresThread: boolean;
  availableDuringTask: boolean;
  mutating: boolean;
  confirmationRequired: boolean;
  limitation?: string;
};

export const fallbackCommands: NativeCommand[] = [
  { name: "model", aliases: [], description: "Choose model and reasoning effort", category: "Session", support: "nativeRpc", requiresThread: true, availableDuringTask: true, mutating: true, confirmationRequired: false },
  { name: "status", aliases: [], description: "Inspect native status and usage", category: "Inspect", support: "nativeRpc", requiresThread: true, availableDuringTask: true, mutating: false, confirmationRequired: false },
  { name: "compact", aliases: [], description: "Compact this conversation", category: "Session", support: "nativeRpc", requiresThread: true, availableDuringTask: false, mutating: true, confirmationRequired: true },
  { name: "new", aliases: [], description: "Create an explicit new session", category: "Session", support: "nativeRpc", requiresThread: false, availableDuringTask: true, mutating: true, confirmationRequired: false },
  { name: "archive", aliases: [], description: "Archive this session", category: "Session", support: "nativeRpc", requiresThread: true, availableDuringTask: true, mutating: true, confirmationRequired: true },
  { name: "rename", aliases: [], description: "Name this session", category: "Session", support: "nativeRpc", requiresThread: true, availableDuringTask: true, mutating: true, confirmationRequired: false },
  { name: "fork", aliases: [], description: "Fork this loaded session", category: "Session", support: "nativeRpc", requiresThread: true, availableDuringTask: false, mutating: true, confirmationRequired: true },
  { name: "plan", aliases: [], description: "Switch future turns to plan mode", category: "Modes", support: "nativeRpc", requiresThread: true, availableDuringTask: true, mutating: true, confirmationRequired: false },
  { name: "goal", aliases: [], description: "Inspect or set the native goal", category: "Modes", support: "nativeRpc", requiresThread: true, availableDuringTask: true, mutating: true, confirmationRequired: false },
  { name: "review", aliases: [], description: "Review current changes", category: "Inspect", support: "nativeRpc", requiresThread: true, availableDuringTask: false, mutating: true, confirmationRequired: true },
  { name: "diff", aliases: [], description: "Inspect workspace changes", category: "Inspect", support: "clientSide", requiresThread: true, availableDuringTask: true, mutating: false, confirmationRequired: false, limitation: "Read-only workspace-bound Git inspection." },
  { name: "skills", aliases: [], description: "Inspect workspace skills", category: "Inspect", support: "nativeRpc", requiresThread: false, availableDuringTask: true, mutating: false, confirmationRequired: false },
  { name: "mcp", aliases: [], description: "Inspect MCP server status", category: "Inspect", support: "nativeRpc", requiresThread: false, availableDuringTask: true, mutating: false, confirmationRequired: false },
  { name: "usage", aliases: [], description: "Inspect account usage and limits", category: "Inspect", support: "nativeRpc", requiresThread: false, availableDuringTask: true, mutating: false, confirmationRequired: false },
  { name: "permissions", aliases: [], description: "View native permission metadata", category: "Security", support: "clientSide", requiresThread: true, availableDuringTask: true, mutating: false, confirmationRequired: false, limitation: "Permission changes stay in the native Codex TUI." },
  { name: "resume", aliases: [], description: "Resume a stored session", category: "Session", support: "nativeRpc", requiresThread: false, availableDuringTask: true, mutating: true, confirmationRequired: true, limitation: "Explicit exact-thread resume only; no implicit or daemon-wide ownership." },
  { name: "approve", aliases: [], description: "Answer a native approval request", category: "Security", support: "clientSide", requiresThread: true, availableDuringTask: true, mutating: true, confirmationRequired: true, limitation: "Only same-connection command/file approvals are answerable." },
  { name: "queue", aliases: [], description: "Manage the local manual task queue", category: "Productivity", support: "clientSide", requiresThread: true, availableDuringTask: true, mutating: false, confirmationRequired: false, limitation: "Tasks never run automatically and stop on uncertainty." },
  { name: "help", aliases: [], description: "Browse CodexPilot capabilities", category: "Help", support: "clientSide", requiresThread: false, availableDuringTask: true, mutating: false, confirmationRequired: false },
  { name: "daemon", aliases: [], description: "Manage the Codex daemon", category: "Security", support: "unsafe", requiresThread: false, availableDuringTask: true, mutating: true, confirmationRequired: true, limitation: "CodexPilot never restarts or reconfigures the native daemon." },
];

export function commandMatches(command: NativeCommand, query: string) {
  const needle = query.trim().toLowerCase();
  return !needle || command.name.includes(needle) || command.description.toLowerCase().includes(needle) || command.category.toLowerCase().includes(needle);
}
