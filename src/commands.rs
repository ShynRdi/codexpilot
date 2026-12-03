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
        CommandSupport::RequiresVerifiedIntegration,
        true,
        true,
        false,
        false,
        Some("A read-only changes panel needs a separately verified workspace boundary.")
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
        "resume",
        "Resume a stored session",
        "Session",
        CommandSupport::Unsupported,
        false,
        true,
        true,
        true,
        Some("Disabled: safe ownership and concurrent-writer guarantees are not established.")
    ),
    command!(
        "approve",
        "Answer a native approval request",
        "Security",
        CommandSupport::Unsafe,
        true,
        true,
        true,
        true,
        Some("Remote approval routing is not exposed; approvals remain fail-closed in Codex.")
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
        "mention",
        "Reference a workspace file",
        "Workspace",
        CommandSupport::RequiresVerifiedIntegration,
        true,
        true,
        false,
        false,
        Some("File references are not yet exposed by the safe web API.")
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
    fn unsafe_and_resume_commands_are_not_native() {
        assert_eq!(
            COMMANDS
                .iter()
                .find(|c| c.name == "resume")
                .unwrap()
                .support,
            CommandSupport::Unsupported
        );
        assert_eq!(
            COMMANDS
                .iter()
                .find(|c| c.name == "approve")
                .unwrap()
                .support,
            CommandSupport::Unsafe
        );
    }
}
