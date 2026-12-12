use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{fs, net::SocketAddr, path::Path};

pub const SCHEMA_VERSION: u32 = 1;
pub const PROVIDERS: &[&str] = &[
    "loopback",
    "built-in-https",
    "existing-vpn",
    "tailscale-serve",
    "tailscale-funnel",
    "cloudflare-named-tunnel",
    "public-ip",
    "ddns",
    "reverse-proxy",
    "quick-tunnel",
];

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ManagedResource {
    pub resource_id: String,
    pub kind: String,
    #[serde(default)]
    pub owner: Option<ProcessOwnership>,
}

/// Identity needed to safely manage a process from a later CodexPilot CLI
/// invocation. A PID is only a locator; start identity and executable are the
/// ownership proof.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProcessOwnership {
    pub owner_token: String,
    pub pid: u32,
    pub start_identity: String,
    pub executable: String,
    pub args: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VerificationState {
    #[default]
    NotConfigured,
    Configured,
    Starting,
    Running,
    Reachable,
    ExternallyVerified,
    Degraded,
    Stopped,
    Blocked,
}

impl From<VerificationState> for String {
    fn from(value: VerificationState) -> Self {
        serde_json::to_value(value)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_else(|| "not_configured".to_owned())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionConfig {
    pub schema_version: u32,
    pub provider_id: String,
    pub backend_bind: String,
    pub external_endpoint: Option<String>,
    pub exposure_mode: String,
    pub resource_id: Option<String>,
    pub provider_version: Option<String>,
    #[serde(default)]
    pub managed_resources: Vec<ManagedResource>,
    pub configuration_fingerprint: Option<String>,
    pub verification_state: VerificationState,
    pub last_verified_at: Option<i64>,
    #[serde(skip)]
    pub provider: String,
    #[serde(skip)]
    pub bind: String,
    #[serde(skip)]
    pub endpoint: Option<String>,
    #[serde(skip)]
    pub tunnel_name: Option<String>,
}

impl ConnectionConfig {
    pub fn new(
        provider: String,
        bind: String,
        endpoint: Option<String>,
        tunnel_name: Option<String>,
    ) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            provider_id: provider.clone(),
            backend_bind: bind.clone(),
            external_endpoint: endpoint.clone(),
            exposure_mode: if provider == "tailscale-funnel"
                || provider == "public-ip"
                || provider == "ddns"
            {
                "public"
            } else {
                "private"
            }
            .to_owned(),
            resource_id: tunnel_name.clone(),
            provider_version: None,
            managed_resources: Vec::new(),
            configuration_fingerprint: None,
            verification_state: VerificationState::Configured,
            last_verified_at: None,
            provider,
            bind,
            endpoint,
            tunnel_name,
        }
    }

    fn sync_legacy(&mut self) {
        self.provider = self.provider_id.clone();
        self.bind = self.backend_bind.clone();
        self.endpoint = self.external_endpoint.clone();
        self.tunnel_name = self.resource_id.clone();
    }

    pub fn validate(&self) -> Result<()> {
        let provider = if self.provider_id.is_empty() {
            &self.provider
        } else {
            &self.provider_id
        };
        if !PROVIDERS.contains(&provider.as_str()) {
            bail!("unsupported connection provider: {provider}");
        }
        let bind = if self.backend_bind.is_empty() {
            &self.bind
        } else {
            &self.backend_bind
        };
        let address: SocketAddr = bind
            .parse()
            .context("connection bind must be a socket address")?;
        if provider == "loopback" && !address.ip().is_loopback() {
            bail!("loopback provider requires a loopback bind address");
        }
        if matches!(provider.as_str(), "tailscale-serve" | "tailscale-funnel")
            && address.port() == 0
        {
            bail!("Tailscale providers require a non-zero local port");
        }
        if provider == "cloudflare-named-tunnel"
            && self
                .resource_id
                .as_deref()
                .or(self.tunnel_name.as_deref())
                .is_none_or(|name| !valid_name(name))
        {
            bail!("Cloudflare named tunnel requires a safe tunnel name");
        }
        if self.exposure_mode == "public" {
            if !address.ip().is_loopback() {
                bail!("public providers require the backend to remain loopback-bound");
            }
            if !self
                .external_endpoint
                .as_deref()
                .is_some_and(|endpoint| endpoint.starts_with("https://"))
            {
                bail!("public providers require a verified HTTPS external endpoint");
            }
        }
        Ok(())
    }

    pub fn start_plan(&self) -> Result<Option<super::manager::CommandPlan>> {
        super::manager::start_plan(self)
    }
    pub fn stop_plan(&self) -> Result<Option<super::manager::CommandPlan>> {
        super::manager::stop_plan(self)
    }
}

pub fn load(path: &Path) -> Result<Option<ConnectionConfig>> {
    if !path.exists() {
        return Ok(None);
    }
    let data =
        fs::read(path).with_context(|| format!("read connection setup {}", path.display()))?;
    let raw: serde_json::Value =
        serde_json::from_slice(&data).context("invalid connection setup")?;
    let mut config = if raw.get("schemaVersion").is_some() {
        serde_json::from_value(raw).context("invalid versioned connection setup")?
    } else {
        let legacy: LegacyConfig =
            serde_json::from_value(raw).context("invalid legacy connection setup")?;
        ConnectionConfig::new(
            legacy.provider,
            legacy.bind,
            legacy.endpoint,
            legacy.tunnel_name,
        )
    };
    config.sync_legacy();
    config.validate()?;
    Ok(Some(config))
}

pub fn save(path: &Path, config: &ConnectionConfig) -> Result<()> {
    let mut value = config.clone();
    value.schema_version = SCHEMA_VERSION;
    value.provider_id = if value.provider_id.is_empty() {
        value.provider.clone()
    } else {
        value.provider_id.clone()
    };
    value.backend_bind = if value.backend_bind.is_empty() {
        value.bind.clone()
    } else {
        value.backend_bind.clone()
    };
    value.validate()?;
    let parent = path.parent().context("connection setup has no parent")?;
    fs::create_dir_all(parent)?;
    let lock = path.with_extension("json.lock");
    let _guard = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock)
        .context("connection configuration is already being changed")?;
    let temporary = path.with_extension("json.tmp");
    let result = (|| {
        fs::write(&temporary, serde_json::to_vec_pretty(&value)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600))?;
        }
        fs::rename(&temporary, path)?;
        Ok::<(), anyhow::Error>(())
    })();
    let _ = fs::remove_file(&lock);
    result
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyConfig {
    provider: String,
    bind: String,
    endpoint: Option<String>,
    tunnel_name: Option<String>,
}

fn valid_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_connection_config_migrates_without_persisting_pid_or_legacy_keys() {
        let root =
            std::env::temp_dir().join(format!("codexpilot-connectivity-{}", std::process::id()));
        let path = root.join("connections.json");
        fs::create_dir_all(&root).unwrap();
        fs::write(&path, r#"{"provider":"loopback","bind":"127.0.0.1:8787","endpoint":null,"tunnelName":null,"pid":42}"#).unwrap();
        let config = load(&path).unwrap().unwrap();
        assert_eq!(config.schema_version, SCHEMA_VERSION);
        save(&path, &config).unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("schemaVersion"));
        assert!(saved.contains("providerId"));
        assert!(!saved.contains("\"pid\""));
        assert!(!saved.contains("\"provider\""));
        let _ = fs::remove_dir_all(root);
    }
}
