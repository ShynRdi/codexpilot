use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VersionProbe {
    pub args: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AgentManifest {
    pub schema_version: u32,
    pub provider_id: String,
    pub display_name: String,
    pub protocol: String,
    pub supported_platforms: Vec<String>,
    pub executable_candidates: Vec<String>,
    pub version_probe: VersionProbe,
    pub launch_arguments: Vec<String>,
    pub authentication_instructions: String,
    pub official_documentation: String,
    pub supported_adapter_versions: Vec<String>,
    pub known_limitations: Vec<String>,
}

const MANIFESTS: &[&str] = &[
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/resources/agents/codex.json"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/resources/agents/claude-code.json"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/resources/agents/opencode.json"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/resources/agents/github-copilot-cli.json"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/resources/agents/antigravity-cli.json"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/resources/agents/gemini-cli.json"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/resources/agents/cursor-cli.json"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/resources/agents/qwen-code.json"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/resources/agents/hermes-agent.json"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/resources/agents/custom-acp.json"
    )),
];

pub fn all() -> Result<Vec<AgentManifest>> {
    MANIFESTS
        .iter()
        .map(|raw| {
            let manifest: AgentManifest =
                serde_json::from_str(raw).context("parse built-in agent manifest")?;
            if manifest.schema_version != 1 {
                anyhow::bail!(
                    "unsupported built-in agent manifest schema for {}",
                    manifest.provider_id
                );
            }
            Ok(manifest)
        })
        .collect()
}

pub fn get(provider_id: &str) -> Result<AgentManifest> {
    all()?
        .into_iter()
        .find(|manifest| manifest.provider_id == provider_id)
        .with_context(|| format!("unknown agent provider {provider_id}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_manifest_is_versioned_and_has_a_launch_contract() {
        let manifests = all().unwrap();
        assert_eq!(manifests.len(), 10);
        for manifest in manifests {
            assert_eq!(manifest.schema_version, 1);
            assert!(!manifest.provider_id.is_empty());
            assert!(!manifest.display_name.is_empty());
            assert!(!manifest.protocol.is_empty());
            assert!(!manifest.version_probe.args.is_empty());
            assert!(!manifest.official_documentation.is_empty());
            if manifest.provider_id != "codex" && manifest.provider_id != "custom-acp" {
                assert!(!manifest.executable_candidates.is_empty());
            }
        }
    }
}
