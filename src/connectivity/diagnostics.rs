use super::{config::ConnectionConfig, manager::ProviderStatus};
use anyhow::Result;

pub fn diagnose(
    config: Option<&ConnectionConfig>,
    status: Option<&ProviderStatus>,
) -> Result<serde_json::Value> {
    Ok(serde_json::json!({
        "configured": config.is_some(),
        "state": status.map(|value| value.state.clone()).unwrap_or_else(|| "not_configured".to_owned()),
        "endpoint": config.and_then(|value| value.external_endpoint.clone()),
        "prerequisites": status.map(|value| value.prerequisites.clone()).unwrap_or_default(),
        "ownership": "CodexPilot-owned resources only"
    }))
}
