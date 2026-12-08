use serde::Serialize;
use serde_json::{json, Value};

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

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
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
}
