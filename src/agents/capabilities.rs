pub use crate::agent::{AgentCapabilities, CapabilityStatus};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NegotiatedCapabilities {
    pub protocol_version: u64,
    pub load_session: bool,
    pub list_sessions: bool,
    pub prompt: bool,
    pub cancel: bool,
    pub models: bool,
    pub modes: bool,
    pub commands: bool,
    pub prompt_content_types: Vec<String>,
}

impl NegotiatedCapabilities {
    pub fn from_initialize(response: &Value) -> Self {
        let session = response
            .get("agentCapabilities")
            .and_then(|value| value.get("sessionCapabilities"));
        let prompt = response
            .get("agentCapabilities")
            .and_then(|value| value.get("promptCapabilities"));
        Self {
            protocol_version: response
                .get("protocolVersion")
                .and_then(Value::as_u64)
                .unwrap_or_default(),
            load_session: response
                .get("agentCapabilities")
                .and_then(|value| value.get("loadSession"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
            list_sessions: session.and_then(|value| value.get("list")).is_some(),
            prompt: true,
            cancel: true,
            models: session.and_then(|value| value.get("model")).is_some(),
            modes: session.and_then(|value| value.get("mode")).is_some(),
            commands: prompt.and_then(|value| value.get("commands")).is_some(),
            prompt_content_types: prompt
                .and_then(|value| value.get("contentTypes"))
                .and_then(Value::as_array)
                .map(|values| {
                    values
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}
