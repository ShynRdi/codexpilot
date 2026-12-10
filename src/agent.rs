use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use crate::acp_runtime::{ManagedAcpConfig, ManagedAcpRuntime};
use crate::agents::manifests::{self, AgentManifest};
use anyhow::{bail, Context, Result};
use tokio::process::Command;
use tokio::time::{timeout, Duration};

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
    pub availability_status: String,
    pub evidence: String,
    pub authentication: String,
    pub capabilities: AgentCapabilities,
    pub limitation: Option<String>,
    pub manifest: Option<AgentManifest>,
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
    #[serde(default)]
    pub probe: Option<ProbeRecord>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeRecord {
    pub tested_version: Option<String>,
    pub evidence: String,
    pub negotiated_capabilities: Value,
    pub observed_at: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentConfigFile {
    pub schema_version: u32,
    #[serde(default)]
    pub providers: Vec<ConfiguredAgent>,
}

pub const PROVIDER_IDS: &[&str] = &[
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

/// Locate an executable without scanning arbitrary disk locations. Detection
/// is intentionally read-only; only an explicitly configured canonical path
/// may later be launched by the managed runtime.
pub fn find_executable(candidates: &[String]) -> Option<std::path::PathBuf> {
    let mut locations = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default();
    if let Some(home) = std::env::var_os("HOME") {
        let home = std::path::PathBuf::from(home);
        locations.extend([
            home.join(".local/bin"),
            home.join(".npm-global/bin"),
            home.join(".cargo/bin"),
        ]);
    }
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        locations.push(std::path::PathBuf::from(local_app_data).join("Programs"));
    }
    locations.extend([
        std::path::PathBuf::from("/usr/local/bin"),
        std::path::PathBuf::from("/opt/homebrew/bin"),
    ]);
    for candidate in candidates {
        let candidate_path = std::path::Path::new(candidate);
        if candidate_path.is_absolute() && candidate_path.is_file() {
            if let Ok(path) = std::fs::canonicalize(candidate_path) {
                return Some(path);
            }
        }
        for directory in &locations {
            let path = directory.join(candidate);
            if path.is_file() {
                if let Ok(path) = std::fs::canonicalize(&path) {
                    return Some(path);
                }
            }
            #[cfg(windows)]
            if path.with_extension("exe").is_file() {
                if let Ok(path) = std::fs::canonicalize(path.with_extension("exe")) {
                    return Some(path);
                }
            }
        }
    }
    None
}

pub fn save_config(path: &std::path::Path, config: &AgentConfigFile) -> Result<()> {
    if config.schema_version != 1 {
        bail!("unsupported agents.json schema version");
    }
    let parent = path.parent().context("agent configuration has no parent")?;
    std::fs::create_dir_all(parent)?;
    let lock = path.with_extension("json.lock");
    let _guard = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock)
        .context("agent configuration is already being changed")?;
    let temporary = path.with_extension("json.tmp");
    let result = (|| -> Result<()> {
        std::fs::write(&temporary, serde_json::to_vec_pretty(config)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&temporary, path)?;
        Ok(())
    })();
    let _ = std::fs::remove_file(lock);
    result
}

pub async fn probe_configured_agent(config: &ConfiguredAgent) -> Result<ProbeRecord> {
    let executable = std::fs::canonicalize(&config.executable)
        .with_context(|| format!("resolve agent executable {}", config.executable))?;
    let manifest = manifests::get(&config.provider_id)?;
    let version = timeout(
        Duration::from_secs(10),
        Command::new(&executable)
            .args(&manifest.version_probe.args)
            .output(),
    )
    .await
    .context("agent version probe timed out")??;
    let tested_version = if version.status.success() {
        let text = String::from_utf8_lossy(&version.stdout).trim().to_owned();
        (text.len() <= 160 && !text.contains('\n') && !text.contains('\r')).then_some(text)
    } else {
        None
    };
    let cwd = config
        .workspace_roots
        .first()
        .map(std::path::PathBuf::from)
        .unwrap_or(std::env::current_dir()?);
    let provider = ManagedAcpProvider::from_configured(config, cwd)?;
    let (runtime, initialize) = provider.connect_with_capabilities().await?;
    let capabilities = json!({
        "protocolVersion": initialize.get("protocolVersion").cloned().unwrap_or(Value::Null),
        "agentCapabilities": initialize.get("agentCapabilities").cloned().unwrap_or(Value::Null)
    });
    runtime.shutdown().await?;
    Ok(ProbeRecord {
        tested_version,
        evidence: "REAL_HANDSHAKE_VERIFIED".to_owned(),
        negotiated_capabilities: capabilities,
        observed_at: unix_now(),
    })
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_secs() as i64)
        .unwrap_or_default()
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
        let manifest = manifests::get(provider_id)?;
        if provider_id == "codex" {
            bail!("native Codex uses the existing app-server adapter, not managed ACP");
        }
        let args = manifest.launch_arguments.clone();
        Ok(Self {
            descriptor: managed_acp_descriptor(&manifest),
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
        } else if config.provider_id == "gemini-cli"
            && config.args == ["--experimental-acp".to_owned()]
        {
            // Gemini documented the legacy flag for older installations. It
            // remains an explicit host-local choice and is never accepted from
            // a remote request.
            provider.config.args = config.args.clone();
            provider.descriptor.limitation = Some(
                "Using the explicitly configured legacy --experimental-acp flag; verify the installed Gemini CLI version.".to_owned(),
            );
        } else if !config.args.is_empty() && config.args != provider.config.args {
            bail!(
                "launch arguments for {} are fixed by its adapter",
                config.provider_id
            )
        }
        provider.config.instance_id = config.instance_id.clone();
        provider.descriptor.display_name = config.display_name.clone();
        provider.descriptor.availability_status = if config.enabled {
            "available".to_owned()
        } else {
            "configured".to_owned()
        };
        if let Some(probe) = &config.probe {
            provider.descriptor.evidence = probe.evidence.clone();
            provider.descriptor.version = probe
                .tested_version
                .clone()
                .unwrap_or_else(|| "unknown".to_owned());
            let negotiated = crate::agents::capabilities::NegotiatedCapabilities::from_initialize(
                &probe.negotiated_capabilities,
            );
            provider.descriptor.capabilities = capabilities_from_negotiated(&negotiated);
        }
        Ok(provider)
    }

    pub async fn connect(&self) -> Result<ManagedAcpRuntime> {
        let (runtime, _) = self.connect_with_capabilities().await?;
        Ok(runtime)
    }

    pub async fn connect_with_capabilities(&self) -> Result<(ManagedAcpRuntime, Value)> {
        if self.descriptor.status == CapabilityStatus::Unsupported
            || self.descriptor.status == CapabilityStatus::Blocked
        {
            bail!(
                "agent provider is not enabled: {}",
                self.descriptor.display_name
            );
        }
        let runtime = ManagedAcpRuntime::spawn(self.config.clone()).await?;
        match runtime.initialize().await {
            Ok(response) => Ok((runtime, response)),
            Err(error) => {
                let _ = runtime.shutdown().await;
                Err(error)
            }
        }
    }
}

fn capabilities_from_negotiated(
    negotiated: &crate::agents::capabilities::NegotiatedCapabilities,
) -> AgentCapabilities {
    let supported = |value| {
        if value {
            CapabilityStatus::Experimental
        } else {
            CapabilityStatus::Unsupported
        }
    };
    AgentCapabilities {
        discovery: supported(negotiated.list_sessions),
        history: supported(negotiated.load_session),
        resume: supported(negotiated.load_session),
        live_attach: CapabilityStatus::Unsupported,
        streaming: supported(negotiated.prompt),
        tools: CapabilityStatus::Unsupported,
        permissions: CapabilityStatus::Experimental,
        cancellation: supported(negotiated.cancel),
        steering: CapabilityStatus::Unsupported,
        models: supported(negotiated.models),
        attachments: if negotiated
            .prompt_content_types
            .iter()
            .any(|value| value == "image")
        {
            CapabilityStatus::Experimental
        } else {
            CapabilityStatus::Unsupported
        },
        usage: CapabilityStatus::Unsupported,
        commands: supported(negotiated.commands),
    }
}

/// Convert the actual ACP initialize response into the capability contract
/// exposed by the universal API. The negotiated response is retained alongside
/// the normalized statuses so the UI can display provider-owned model metadata
/// without inventing model names from a manifest.
pub fn negotiated_capability_snapshot(response: &Value) -> Value {
    let negotiated = crate::agents::capabilities::NegotiatedCapabilities::from_initialize(response);
    let mut snapshot = serde_json::to_value(capabilities_from_negotiated(&negotiated))
        .unwrap_or_else(|_| json!({}));
    snapshot["protocolVersion"] = json!(negotiated.protocol_version);
    snapshot["negotiated"] = response
        .get("agentCapabilities")
        .cloned()
        .unwrap_or(Value::Null);
    snapshot
}

fn managed_acp_descriptor(manifest: &AgentManifest) -> AgentDescriptor {
    let capabilities = AgentCapabilities {
        // A manifest is a launch contract, not capability evidence. These are
        // replaced only after a successful ACP initialize handshake.
        discovery: CapabilityStatus::Unsupported,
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
    };
    AgentDescriptor {
        provider_id: manifest.provider_id.clone(),
        display_name: manifest.display_name.clone(),
        protocol: manifest.protocol.clone(),
        version: "v1".to_owned(),
        status: CapabilityStatus::Experimental,
        availability_status: "configured".to_owned(),
        evidence: "MANIFEST_VALIDATED".to_owned(),
        authentication: "provider_owned".to_owned(),
        capabilities,
        limitation: Some(manifest.known_limitations.join(" ")),
        manifest: Some(manifest.clone()),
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
            availability_status: "available".to_owned(),
            evidence: "REAL_HANDSHAKE_VERIFIED".to_owned(),
            authentication: "provider_owned".to_owned(),
            capabilities,
            limitation: Some(
                "Unloaded-session ownership and other-client approvals remain fail-closed."
                    .to_owned(),
            ),
            manifest: manifests::get("codex").ok(),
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
        for manifest in manifests::all()
            .unwrap_or_default()
            .into_iter()
            .filter(|manifest| manifest.provider_id != "codex")
        {
            let installed = find_executable(&manifest.executable_candidates).is_some();
            registry.descriptors.push(AgentDescriptor {
                provider_id: manifest.provider_id.clone(),
                display_name: manifest.display_name.clone(),
                protocol: manifest.protocol.clone(),
                version: "unknown".to_owned(),
                status: CapabilityStatus::Experimental,
                availability_status: if installed {
                    "installed"
                } else {
                    "not_installed"
                }
                .to_owned(),
                evidence: "MANIFEST_VALIDATED".to_owned(),
                authentication: "unknown".to_owned(),
                capabilities: AgentCapabilities {
                    // Executable detection and a manifest do not establish
                    // runtime capabilities. Probe/initialize is authoritative.
                    discovery: CapabilityStatus::Unsupported,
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
                limitation: Some(manifest.known_limitations.join(" ")),
                manifest: Some(manifest),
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
        assert_eq!(antigravity["status"], "EXPERIMENTAL");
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
        assert_eq!(opencode.descriptor.protocol, "acp-v1-stdio");

        let copilot = ManagedAcpProvider::for_known_provider(
            "github-copilot-cli",
            std::path::PathBuf::from("/usr/local/bin/copilot"),
            cwd.clone(),
        )
        .unwrap();
        assert_eq!(copilot.config.args, ["--acp"]);

        let gemini = ManagedAcpProvider::for_known_provider(
            "gemini-cli",
            std::path::PathBuf::from("/usr/local/bin/gemini"),
            cwd,
        )
        .unwrap();
        assert_eq!(gemini.config.args, ["--acp"]);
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
            Err(error) => assert!(error.to_string().contains("unknown agent provider")),
        }
    }

    #[test]
    fn every_acp_manifest_maps_to_its_fixed_launch_arguments() {
        for manifest in manifests::all().unwrap() {
            if manifest.provider_id == "codex" || manifest.provider_id == "custom-acp" {
                continue;
            }
            let provider = ManagedAcpProvider::for_known_provider(
                &manifest.provider_id,
                std::path::PathBuf::from("/tmp/codexpilot-fixture-agent"),
                std::env::current_dir().unwrap(),
            )
            .unwrap();
            assert_eq!(provider.config.args, manifest.launch_arguments);
            assert_eq!(provider.config.provider_id, manifest.provider_id);
        }
    }

    #[test]
    fn gemini_legacy_acp_flag_is_explicitly_host_local() {
        let config = ConfiguredAgent {
            provider_id: "gemini-cli".to_owned(),
            instance_id: "gemini-legacy".to_owned(),
            display_name: "Gemini CLI".to_owned(),
            executable: std::env::current_exe()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            args: vec!["--experimental-acp".to_owned()],
            enabled: true,
            protocol: "acp".to_owned(),
            workspace_roots: vec![std::env::current_dir()
                .unwrap()
                .to_string_lossy()
                .into_owned()],
            probe: None,
        };
        let provider =
            ManagedAcpProvider::from_configured(&config, std::env::current_dir().unwrap()).unwrap();
        assert_eq!(provider.config.args, ["--experimental-acp"]);
    }
}
