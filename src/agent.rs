use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use crate::acp_runtime::{ManagedAcpConfig, ManagedAcpRuntime};
use anyhow::{bail, Context, Result};

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CapabilityStatus {
    Verified,
    Experimental,
    Unsupported,
    Blocked,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AgentCapabilities {
    pub discovery: CapabilityStatus,
    pub history: CapabilityStatus,
    pub resume: CapabilityStatus,
    pub live_attach: CapabilityStatus,
    pub streaming: CapabilityStatus,
    pub tools: CapabilityStatus,
    pub permissions: CapabilityStatus,
    pub cancellation: CapabilityStatus,
    pub steering: CapabilityStatus,
    pub models: CapabilityStatus,
    pub attachments: CapabilityStatus,
    pub usage: CapabilityStatus,
    pub commands: CapabilityStatus,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AgentDescriptor {
    pub provider_id: String,
    pub display_name: String,
    pub protocol: String,
    pub version: String,
    pub status: CapabilityStatus,
    pub capabilities: AgentCapabilities,
    pub limitation: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AgentInstance {
    pub provider_id: String,
    pub instance_id: String,
    pub label: String,
    pub status: CapabilityStatus,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfiguredAgent {
    pub provider_id: String,
    pub instance_id: String,
    pub display_name: String,
    pub executable: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub enabled: bool,
    pub protocol: String,
    #[serde(default)]
    pub workspace_roots: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentConfigFile {
    pub schema_version: u32,
    #[serde(default)]
    pub providers: Vec<ConfiguredAgent>,
}

const PROVIDER_IDS: &[&str] = &[
    "codex",
    "opencode",
    "claude-code",
    "github-copilot-cli",
    "gemini-cli",
    "antigravity-cli",
    "cursor-cli",
    "hermes-agent",
    "qwen-code",
    "custom-acp",
];

pub fn load_config(path: &std::path::Path) -> Result<AgentConfigFile> {
    if !path.exists() {
        return Ok(AgentConfigFile {
            schema_version: 1,
            providers: Vec::new(),
        });
    }
    let bytes = std::fs::read(path)
        .with_context(|| format!("read agent configuration {}", path.display()))?;
    let config: AgentConfigFile = serde_json::from_slice(&bytes).context("parse agents.json")?;
    if config.schema_version != 1 {
        bail!("unsupported agents.json schema version")
    }
    for provider in &config.providers {
        if !PROVIDER_IDS.contains(&provider.provider_id.as_str()) {
            bail!("unsupported provider identifier {}", provider.provider_id)
        }
        if provider.instance_id.trim().is_empty() || provider.instance_id.len() > 128 {
            bail!("invalid agent instance identifier")
        }
        if provider.protocol != "acp" && provider.provider_id != "codex" {
            bail!("unsupported protocol for {}", provider.provider_id)
        }
        if provider.provider_id != "codex" {
            let executable = std::fs::canonicalize(&provider.executable)
                .with_context(|| format!("resolve agent executable {}", provider.executable))?;
            if !executable.is_file() {
                bail!("agent executable is not a file")
            }
        }
        if provider
            .args
            .iter()
            .any(|arg| arg.contains('\0') || arg.len() > 4096)
        {
            bail!("agent launch arguments are invalid")
        }
        for root in &provider.workspace_roots {
            let root = std::fs::canonicalize(root)
                .with_context(|| format!("resolve workspace root {root}"))?;
            if !root.is_dir() {
                bail!("workspace root is not a directory")
            }
        }
    }
    Ok(config)
}

#[derive(Clone, Debug, Hash, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionIdentity {
    pub provider_id: String,
    pub instance_id: String,
    pub native_session_id: String,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SessionOperation {
    Create,
    Resume,
    Attach,
    Observe,
    Control,
}

pub trait AgentProvider: Send + Sync {
    fn descriptor(&self) -> AgentDescriptor;
    fn instances(&self) -> Vec<AgentInstance>;
}

#[derive(Clone)]
pub struct ManagedAcpProvider {
    pub descriptor: AgentDescriptor,
    pub config: ManagedAcpConfig,
}

impl AgentProvider for ManagedAcpProvider {
    fn descriptor(&self) -> AgentDescriptor {
        self.descriptor.clone()
    }

    fn instances(&self) -> Vec<AgentInstance> {
        vec![AgentInstance {
            provider_id: self.config.provider_id.clone(),
            instance_id: self.config.instance_id.clone(),
            label: format!("Managed {} ACP agent", self.descriptor.display_name),
            status: self.descriptor.status,
        }]
    }
}

impl ManagedAcpProvider {
    /// Build a provider only for integrations whose documented CLI exposes ACP
    /// over stdio. The executable path is supplied by the operator; arguments
    /// are fixed here so API callers cannot turn this into a shell launcher.
    pub fn for_known_provider(
        provider_id: &str,
        executable: std::path::PathBuf,
        cwd: std::path::PathBuf,
    ) -> Result<Self> {
        let (display_name, args) = match provider_id {
            "opencode" => ("OpenCode", vec!["acp".to_owned()]),
            "github-copilot-cli" => (
                "GitHub Copilot CLI",
                vec!["--acp".to_owned(), "--stdio".to_owned()],
            ),
            "gemini-cli" => ("Gemini CLI", vec!["--experimental-acp".to_owned()]),
            "custom-acp" => ("Custom ACP agent", Vec::new()),
            other => bail!("no verified managed ACP adapter for provider {other}"),
        };
        Ok(Self {
            descriptor: managed_acp_descriptor(provider_id, display_name),
            config: ManagedAcpConfig {
                provider_id: provider_id.to_owned(),
                instance_id: format!("{provider_id}-managed"),
                executable,
                args,
                cwd,
            },
        })
    }

    pub fn from_configured(config: &ConfiguredAgent, cwd: std::path::PathBuf) -> Result<Self> {
        let executable = std::fs::canonicalize(&config.executable)
            .with_context(|| format!("resolve agent executable {}", config.executable))?;
        let mut provider = Self::for_known_provider(&config.provider_id, executable, cwd)?;
        if config.provider_id == "custom-acp" {
            provider.config.args = config.args.clone();
        } else if !config.args.is_empty() && config.args != provider.config.args {
            bail!(
                "launch arguments for {} are fixed by its adapter",
                config.provider_id
            )
        }
        provider.config.instance_id = config.instance_id.clone();
        provider.descriptor.display_name = config.display_name.clone();
        Ok(provider)
    }

    pub async fn connect(&self) -> Result<ManagedAcpRuntime> {
        if self.descriptor.status == CapabilityStatus::Unsupported
            || self.descriptor.status == CapabilityStatus::Blocked
        {
            bail!(
                "agent provider is not enabled: {}",
                self.descriptor.display_name
            );
        }
        let runtime = ManagedAcpRuntime::spawn(self.config.clone()).await?;
        runtime.initialize().await?;
        Ok(runtime)
    }
}

fn managed_acp_descriptor(provider_id: &str, display_name: &str) -> AgentDescriptor {
    let capabilities = AgentCapabilities {
        discovery: CapabilityStatus::Experimental,
        history: CapabilityStatus::Experimental,
        resume: CapabilityStatus::Experimental,
        live_attach: CapabilityStatus::Experimental,
        streaming: CapabilityStatus::Experimental,
        tools: CapabilityStatus::Experimental,
        permissions: CapabilityStatus::Experimental,
        cancellation: CapabilityStatus::Experimental,
        steering: CapabilityStatus::Unsupported,
        models: CapabilityStatus::Experimental,
        attachments: CapabilityStatus::Unsupported,
        usage: CapabilityStatus::Unsupported,
        commands: CapabilityStatus::Unsupported,
    };
    AgentDescriptor {
        provider_id: provider_id.to_owned(),
        display_name: display_name.to_owned(),
        protocol: "agent-client-protocol-stdio".to_owned(),
        version: "v1".to_owned(),
        status: CapabilityStatus::Experimental,
        capabilities,
        limitation: Some(
            "ACP support is experimental and depends on the locally installed CLI and its authentication state."
                .to_owned(),
        ),
    }
}

#[derive(Clone, Default)]
pub struct SessionRouter {
    sessions: Arc<Mutex<HashMap<SessionIdentity, ManagedAcpRuntime>>>,
}

impl SessionRouter {
    pub fn register(
        &self,
        runtime: ManagedAcpRuntime,
        native_session_id: &str,
    ) -> Result<SessionIdentity> {
        let identity = runtime.identity(native_session_id)?;
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| anyhow::anyhow!("session router unavailable"))?;
        if sessions.contains_key(&identity) {
            bail!("session identity is already registered");
        }
        sessions.insert(identity.clone(), runtime);
        Ok(identity)
    }

    pub fn route(&self, identity: &SessionIdentity) -> Result<ManagedAcpRuntime> {
        self.sessions
            .lock()
            .map_err(|_| anyhow::anyhow!("session router unavailable"))?
            .get(identity)
            .cloned()
            .ok_or_else(|| {
                anyhow::anyhow!("exact provider, instance and session identity is not registered")
            })
    }

    pub fn remove(&self, identity: &SessionIdentity) -> Result<()> {
        self.sessions
            .lock()
            .map_err(|_| anyhow::anyhow!("session router unavailable"))?
            .remove(identity)
            .map(|_| ())
            .ok_or_else(|| anyhow::anyhow!("exact session identity is not registered"))
    }
}

#[derive(Clone, Debug, Default)]
pub struct AgentRegistry {
    descriptors: Vec<AgentDescriptor>,
    instances: Vec<AgentInstance>,
}

impl AgentRegistry {
    pub fn codex(protocol_version: &str) -> Self {
        let capabilities = AgentCapabilities {
            discovery: CapabilityStatus::Verified,
            history: CapabilityStatus::Verified,
            resume: CapabilityStatus::Verified,
            live_attach: CapabilityStatus::Verified,
            streaming: CapabilityStatus::Verified,
            tools: CapabilityStatus::Verified,
            permissions: CapabilityStatus::Verified,
            cancellation: CapabilityStatus::Verified,
            steering: CapabilityStatus::Verified,
            models: CapabilityStatus::Verified,
            attachments: CapabilityStatus::Verified,
            usage: CapabilityStatus::Verified,
            commands: CapabilityStatus::Verified,
        };
        let descriptor = AgentDescriptor {
            provider_id: "codex".to_owned(),
            display_name: "Codex app-server".to_owned(),
            protocol: "documented-json-rpc-websocket".to_owned(),
            version: protocol_version.to_owned(),
            status: CapabilityStatus::Verified,
            capabilities,
            limitation: Some(
                "Unloaded-session ownership and other-client approvals remain fail-closed."
                    .to_owned(),
            ),
        };
        Self {
            descriptors: vec![descriptor],
            instances: vec![AgentInstance {
                provider_id: "codex".to_owned(),
                instance_id: "local-daemon".to_owned(),
                label: "Connected local Codex daemon".to_owned(),
                status: CapabilityStatus::Verified,
            }],
        }
    }

    pub fn snapshot(&self) -> Value {
        json!({
            "providers": self.descriptors,
            "instances": self.instances,
            "sessionIdentity": ["providerId", "instanceId", "nativeSessionId"],
            "unsupportedControls": ["crossProviderTransfer", "unverifiedAgentHierarchy"],
        })
    }

    pub fn universal_catalog(protocol_version: &str) -> Self {
        let mut registry = Self::codex(protocol_version);
        for (provider_id, display_name, status, limitation) in [
            (
                "custom-acp",
                "Custom ACP agent",
                CapabilityStatus::Experimental,
                "Generic ACP is available when an operator supplies an absolute executable and working directory.",
            ),
            (
                "claude-code",
                "Claude Code",
                CapabilityStatus::Unsupported,
                "The official Claude Code integration surface is its CLI/Agent SDK; no ACP adapter is claimed here.",
            ),
            (
                "opencode",
                "OpenCode",
                CapabilityStatus::Experimental,
                "OpenCode ACP is available when the locally installed CLI is launched with its ACP subcommand.",
            ),
            (
                "github-copilot-cli",
                "GitHub Copilot CLI",
                CapabilityStatus::Experimental,
                "GitHub Copilot CLI ACP is available in its documented preview mode when the CLI is installed and authenticated.",
            ),
            (
                "gemini-cli",
                "Gemini CLI",
                CapabilityStatus::Experimental,
                "Gemini CLI ACP is experimental and requires the locally installed CLI's experimental ACP flag.",
            ),
            (
                "cursor-cli",
                "Cursor CLI",
                CapabilityStatus::Unsupported,
                "No verified structured adapter or native runner evidence is present.",
            ),
            (
                "hermes-agent",
                "Hermes Agent",
                CapabilityStatus::Unsupported,
                "No verified structured adapter or native runner evidence is present.",
            ),
            (
                "qwen-code",
                "Qwen Code",
                CapabilityStatus::Unsupported,
                "No verified structured adapter or native runner evidence is present.",
            ),
            (
                "antigravity-cli",
                "Antigravity CLI",
                CapabilityStatus::Unsupported,
                "No verified structured adapter or native runner evidence is present.",
            ),
        ] {
            registry.descriptors.push(AgentDescriptor {
                provider_id: provider_id.to_owned(),
                display_name: display_name.to_owned(),
                protocol: "unverified".to_owned(),
                version: "unknown".to_owned(),
                status,
                capabilities: AgentCapabilities {
                    discovery: status,
                    history: CapabilityStatus::Unsupported,
                    resume: CapabilityStatus::Unsupported,
                    live_attach: CapabilityStatus::Unsupported,
                    streaming: CapabilityStatus::Unsupported,
                    tools: CapabilityStatus::Unsupported,
                    permissions: CapabilityStatus::Unsupported,
                    cancellation: CapabilityStatus::Unsupported,
                    steering: CapabilityStatus::Unsupported,
                    models: CapabilityStatus::Unsupported,
                    attachments: CapabilityStatus::Unsupported,
                    usage: CapabilityStatus::Unsupported,
                    commands: CapabilityStatus::Unsupported,
                },
                limitation: Some(limitation.to_owned()),
            });
        }
        registry
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_registry_is_explicit_about_verified_surface() {
        let registry = AgentRegistry::codex("0.173.0");
        let snapshot = registry.snapshot();
        assert_eq!(snapshot["providers"][0]["providerId"], "codex");
        assert_eq!(snapshot["providers"][0]["status"], "VERIFIED");
        assert_eq!(snapshot["unsupportedControls"][0], "crossProviderTransfer");
    }

    #[test]
    fn session_identity_keeps_provider_and_instance_in_the_key() {
        let left = SessionIdentity {
            provider_id: "codex".to_owned(),
            instance_id: "one".to_owned(),
            native_session_id: "same-native-id".to_owned(),
        };
        let right = SessionIdentity {
            instance_id: "two".to_owned(),
            ..left.clone()
        };
        assert_ne!(left, right);
    }

    #[test]
    fn unverified_integrations_are_catalogued_without_capabilities() {
        let registry = AgentRegistry::universal_catalog("0.173.0");
        let snapshot = registry.snapshot();
        assert_eq!(snapshot["providers"].as_array().unwrap().len(), 10);
        let antigravity = snapshot["providers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|provider| provider["providerId"] == "antigravity-cli")
            .unwrap();
        assert_eq!(antigravity["status"], "UNSUPPORTED");
        assert_eq!(antigravity["capabilities"]["streaming"], "UNSUPPORTED");
    }

    #[test]
    fn known_acp_launchers_use_fixed_protocol_arguments() {
        let cwd = std::env::current_dir().unwrap();
        let opencode = ManagedAcpProvider::for_known_provider(
            "opencode",
            std::path::PathBuf::from("/usr/local/bin/opencode"),
            cwd.clone(),
        )
        .unwrap();
        assert_eq!(opencode.config.args, ["acp"]);
        assert_eq!(opencode.descriptor.protocol, "agent-client-protocol-stdio");

        let copilot = ManagedAcpProvider::for_known_provider(
            "github-copilot-cli",
            std::path::PathBuf::from("/usr/local/bin/copilot"),
            cwd.clone(),
        )
        .unwrap();
        assert_eq!(copilot.config.args, ["--acp", "--stdio"]);

        let gemini = ManagedAcpProvider::for_known_provider(
            "gemini-cli",
            std::path::PathBuf::from("/usr/local/bin/gemini"),
            cwd,
        )
        .unwrap();
        assert_eq!(gemini.config.args, ["--experimental-acp"]);
    }

    #[test]
    fn unknown_provider_cannot_become_an_arbitrary_process_adapter() {
        let result = ManagedAcpProvider::for_known_provider(
            "not-a-provider",
            std::path::PathBuf::from("/tmp/agent"),
            std::env::current_dir().unwrap(),
        );
        match result {
            Ok(_) => panic!("unknown provider must be rejected"),
            Err(error) => assert!(error
                .to_string()
                .contains("no verified managed ACP adapter")),
        }
    }
}
