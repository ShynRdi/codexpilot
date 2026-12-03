use serde::Serialize;

/// The command registry is deliberately an allow-list.  A command is only
/// exposed by the web client when this table says that its native operation is
/// understood by CodexPilot.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CommandSupport {
    NativeRpc,
    ClientSide,
    RequiresVerifiedIntegration,
    Unsupported,
    Unsafe,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandSpec {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub description: &'static str,
    pub category: &'static str,
    pub support: CommandSupport,
    pub requires_thread: bool,
    pub available_during_task: bool,
    pub mutating: bool,
    pub confirmation_required: bool,
    pub limitation: Option<&'static str>,
}

macro_rules! command {
    ($name:literal, $description:literal, $category:literal, $support:expr, $thread:expr, $during:expr, $mutating:expr, $confirm:expr, $limitation:expr) => {
        CommandSpec {
            name: $name,
            aliases: &[],
            description: $description,
            category: $category,
            support: $support,
            requires_thread: $thread,
            available_during_task: $during,
            mutating: $mutating,
            confirmation_required: $confirm,
            limitation: $limitation,
        }
    };
}

/// Version-matched safe surface for Codex 0.173.0.  The complete native
/// inventory, including commands intentionally not exposed here, is recorded
/// in docs/PHASE_04_REPORT.md.
pub const COMMANDS: &[CommandSpec] = &[
    command!(
        "model",
        "Choose the model and reasoning effort",
        "Session",
        CommandSupport::NativeRpc,
        true,
        true,
        true,
        false,
        None
    ),
    command!(
        "status",
        "Inspect native session status and usage",
        "Inspect",
        CommandSupport::NativeRpc,
        true,
        true,
        false,
        false,
        None
    ),
    command!(
        "compact",
        "Compact this conversation with Codex",
        "Session",
        CommandSupport::NativeRpc,
        true,
        false,
        true,
        true,
        None
    ),
    command!(
        "new",
        "Create an explicit new native session",
        "Session",
        CommandSupport::NativeRpc,
        false,
        true,
        true,
        false,
        None
    ),
    command!(
        "rename",
        "Set a human-readable session name",
        "Session",
        CommandSupport::NativeRpc,
        true,
        true,
        true,
        false,
        None
    ),
    command!(
        "fork",
        "Fork this loaded session",
        "Session",
        CommandSupport::NativeRpc,
        true,
        false,
        true,
        true,
        None
    ),
    command!(
        "archive",
        "Archive this session",
        "Session",
        CommandSupport::NativeRpc,
        true,
        true,
        true,
        true,
        None
    ),
    command!(
        "plan",
        "Switch future turns to native plan mode",
        "Modes",
        CommandSupport::NativeRpc,
        true,
        true,
        true,
        false,
        None
    ),
    command!(
        "goal",
        "Inspect or set the native thread goal",
        "Modes",
        CommandSupport::NativeRpc,
        true,
        true,
        true,
        false,
        None
    ),
    command!(
        "review",
        "Ask Codex to review current changes",
        "Inspect",
        CommandSupport::NativeRpc,
        true,
        false,
        true,
        true,
        None
    ),
    command!(
        "skills",
        "Inspect skills available to this workspace",
        "Inspect",
        CommandSupport::NativeRpc,
        false,
        true,
        false,
        false,
        None
    ),
    command!(
        "mcp",
        "Inspect configured MCP server status",
        "Inspect",
        CommandSupport::NativeRpc,
        false,
        true,
        false,
        false,
        None
    ),
    command!(
        "usage",
        "Inspect native account usage and limits",
        "Inspect",
        CommandSupport::NativeRpc,
        false,
        true,
        false,
        false,
        None
    ),
    command!(
        "diff",
        "Inspect workspace changes",
        "Inspect",
        CommandSupport::ClientSide,
        true,
        true,
        false,
        false,
        Some("Read-only Git inspection is bound to the exact native workspace.")
    ),
    command!(
        "mention",
        "Browse safe workspace files to reference",
        "Workspace",
        CommandSupport::ClientSide,
        true,
        true,
        false,
        false,
        Some("References are validated against the exact session workspace.")
    ),
    command!(
        "help",
        "Browse CodexPilot native capabilities",
        "Help",
        CommandSupport::ClientSide,
        false,
        true,
        false,
        false,
        None
    ),
    command!(
        "permissions",
        "View native permission metadata",
        "Security",
        CommandSupport::ClientSide,
        true,
        true,
        false,
        false,
        Some("Permission changes remain in the native Codex TUI.")
    ),
    command!(
        "copy",
        "Copy the latest assistant response",
        "Local",
        CommandSupport::ClientSide,
        true,
        true,
        false,
        false,
        None
    ),
    command!(
        "theme",
        "Switch the local Pilot appearance",
        "Local",
        CommandSupport::ClientSide,
        false,
        true,
        false,
        false,
        None
    ),
    command!(
        "clear",
        "Clear the local composer",
        "Local",
        CommandSupport::ClientSide,
        false,
        true,
        false,
        false,
        None
    ),
    command!(
        "pwd",
        "Show this session workspace",
        "Local",
        CommandSupport::ClientSide,
        true,
        true,
        false,
        false,
        None
    ),
    command!(
        "stop",
        "Interrupt the exact active turn",
        "Session",
        CommandSupport::ClientSide,
        true,
        true,
        true,
        true,
        Some("Equivalent to the exact-turn interrupt control.")
    ),
    command!(
        "queue",
        "Manage this session's manual local task queue",
        "Productivity",
        CommandSupport::ClientSide,
        true,
        true,
        false,
        false,
        Some("Queued tasks are stored locally and execute only after explicit confirmation.")
    ),
    command!(
        "resume",
        "Resume a stored session",
        "Session",
        CommandSupport::NativeRpc,
        false,
        true,
        true,
        true,
        None
    ),
    command!(
        "approve",
        "Answer a native approval request",
        "Security",
        CommandSupport::ClientSide,
        true,
        true,
        true,
        true,
        Some("Only approvals originating on this authenticated Pilot connection can be answered; permission requests remain display-only.")
    ),
    command!(
        "init",
        "Initialize workspace guidance",
        "Workspace",
        CommandSupport::RequiresVerifiedIntegration,
        true,
        false,
        true,
        true,
        Some("Requires a verified workspace-writing integration.")
    ),
    command!(
        "config",
        "Edit Codex configuration",
        "Security",
        CommandSupport::Unsafe,
        false,
        true,
        true,
        true,
        Some("Global configuration is never changed by CodexPilot.")
    ),
    command!(
        "daemon",
        "Manage the Codex daemon",
        "Security",
        CommandSupport::Unsafe,
        false,
        true,
        true,
        true,
        Some("CodexPilot never restarts or reconfigures the native daemon.")
    ),
    command!(
        "mcp-config",
        "Change MCP configuration",
        "Security",
        CommandSupport::Unsafe,
        false,
        true,
        true,
        true,
        Some("MCP configuration changes are not exposed.")
    ),
];

pub fn registry() -> Vec<CommandSpec> {
    COMMANDS.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_has_no_duplicate_names() {
        let mut names = std::collections::BTreeSet::new();
        assert!(COMMANDS.iter().all(|command| names.insert(command.name)));
    }

    #[test]
    fn resume_and_same_connection_approval_are_exposed() {
        assert_eq!(
            COMMANDS
                .iter()
                .find(|c| c.name == "resume")
                .unwrap()
                .support,
            CommandSupport::NativeRpc
        );
        assert_eq!(
            COMMANDS
                .iter()
                .find(|c| c.name == "approve")
                .unwrap()
                .support,
            CommandSupport::ClientSide
        );
    }

    #[test]
    fn queue_is_explicitly_local_and_non_mutating() {
        let queue = COMMANDS
            .iter()
            .find(|command| command.name == "queue")
            .unwrap();
        assert_eq!(queue.support, CommandSupport::ClientSide);
        assert!(!queue.mutating);
        assert!(queue.limitation.unwrap().contains("explicit confirmation"));
    }
}
