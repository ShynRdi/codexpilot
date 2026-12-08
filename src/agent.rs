use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use crate::acp_runtime::{ManagedAcpConfig, ManagedAcpRuntime};
use anyhow::{bail, Result};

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
                "Protocol negotiation is available; no process adapter is enabled yet.",
            ),
            (
                "claude-code",
                "Claude Code",
                CapabilityStatus::Unsupported,
                "No verified structured adapter or native runner evidence is present.",
            ),
            (
                "opencode",
                "OpenCode",
                CapabilityStatus::Unsupported,
                "No verified structured adapter or native runner evidence is present.",
            ),
            (
                "github-copilot-cli",
                "GitHub Copilot CLI",
                CapabilityStatus::Unsupported,
                "The existing GitHub Center is read-only repository metadata, not an agent adapter.",
            ),
            (
                "gemini-cli",
                "Gemini CLI",
                CapabilityStatus::Unsupported,
                "No verified structured adapter or native runner evidence is present.",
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
                "aider",
                "Aider",
                CapabilityStatus::Blocked,
                "Separate protocol, authentication and terms investigation is required.",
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
        let aider = snapshot["providers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|provider| provider["providerId"] == "aider")
            .unwrap();
        assert_eq!(aider["status"], "BLOCKED");
        assert_eq!(aider["capabilities"]["streaming"], "UNSUPPORTED");
    }
}
