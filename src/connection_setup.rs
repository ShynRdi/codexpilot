//! Explicit, local connection setup and lifecycle plans.
//!
//! This module contains only allow-listed provider commands. It never accepts
//! a shell fragment and it deliberately keeps secrets out of the persisted
//! setup file. Operators still approve each mutating `connect start/stop` call.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{fs, net::SocketAddr, path::Path};

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionConfig {
    pub provider: String,
    pub bind: String,
    pub endpoint: Option<String>,
    pub tunnel_name: Option<String>,
    #[serde(default)]
    pub pid: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandPlan {
    pub program: &'static str,
    pub args: Vec<String>,
}

impl ConnectionConfig {
    pub fn validate(&self) -> Result<()> {
        if !PROVIDERS.contains(&self.provider.as_str()) {
            bail!("unsupported connection provider: {}", self.provider);
        }
        let bind: SocketAddr = self
            .bind
            .parse()
            .context("connection bind must be a socket address")?;
        if !bind.ip().is_loopback() && self.provider == "loopback" {
            bail!("loopback provider requires a loopback bind address");
        }
        if matches!(
            self.provider.as_str(),
            "tailscale-serve" | "tailscale-funnel"
        ) && bind.port() == 0
        {
            bail!("Tailscale providers require a non-zero local port");
        }
        if self.provider == "cloudflare-named-tunnel"
            && self
                .tunnel_name
                .as_deref()
                .is_none_or(|name| !valid_name(name))
        {
            bail!("Cloudflare named tunnel requires a safe tunnel name");
        }
        Ok(())
    }

    pub fn start_plan(&self) -> Result<Option<CommandPlan>> {
        self.validate()?;
        let port = self
            .bind
            .parse::<SocketAddr>()
            .context("connection bind must be a socket address")?
            .port();
        Ok(match self.provider.as_str() {
            "tailscale-serve" => Some(CommandPlan {
                program: "tailscale",
                args: vec!["serve".into(), "--bg".into(), port.to_string()],
            }),
            "tailscale-funnel" => Some(CommandPlan {
                program: "tailscale",
                args: vec!["funnel".into(), "--bg".into(), port.to_string()],
            }),
            "cloudflare-named-tunnel" => Some(CommandPlan {
                program: "cloudflared",
                args: vec![
                    "tunnel".into(),
                    "run".into(),
                    self.tunnel_name.clone().unwrap_or_default(),
                ],
            }),
            "quick-tunnel" => None,
            _ => None,
        })
    }

    pub fn stop_plan(&self) -> Result<Option<CommandPlan>> {
        self.validate()?;
        Ok(match self.provider.as_str() {
            "tailscale-serve" => Some(CommandPlan {
                program: "tailscale",
                args: vec!["serve".into(), "off".into()],
            }),
            "tailscale-funnel" => Some(CommandPlan {
                program: "tailscale",
                args: vec!["funnel".into(), "reset".into()],
            }),
            "cloudflare-named-tunnel" => None,
            "quick-tunnel" => None,
            _ => None,
        })
    }
}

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

pub fn load(path: &Path) -> Result<Option<ConnectionConfig>> {
    if !path.exists() {
        return Ok(None);
    }
    let data =
        fs::read(path).with_context(|| format!("read connection setup {}", path.display()))?;
    let config: ConnectionConfig =
        serde_json::from_slice(&data).context("invalid connection setup")?;
    config.validate()?;
    Ok(Some(config))
}

pub fn save(path: &Path, config: &ConnectionConfig) -> Result<()> {
    config.validate()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, serde_json::to_vec_pretty(config)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600))?;
    }
    fs::rename(temporary, path)?;
    Ok(())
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

    fn config(provider: &str) -> ConnectionConfig {
        ConnectionConfig {
            provider: provider.to_owned(),
            bind: "127.0.0.1:8787".to_owned(),
            endpoint: None,
            tunnel_name: Some("codexpilot-test".to_owned()),
            pid: None,
        }
    }

    #[test]
    fn provider_plans_are_fixed_and_shell_free() {
        assert_eq!(
            config("tailscale-serve").start_plan().unwrap(),
            Some(CommandPlan {
                program: "tailscale",
                args: vec!["serve".into(), "--bg".into(), "8787".into()]
            })
        );
        assert_eq!(
            config("tailscale-funnel").stop_plan().unwrap(),
            Some(CommandPlan {
                program: "tailscale",
                args: vec!["funnel".into(), "reset".into()]
            })
        );
        assert_eq!(config("quick-tunnel").start_plan().unwrap(), None);
    }

    #[test]
    fn cloudflare_name_is_required_and_never_treated_as_shell_text() {
        let mut value = config("cloudflare-named-tunnel");
        value.tunnel_name = Some("name; echo leaked".to_owned());
        assert!(value.validate().is_err());
        value.tunnel_name = Some("safe-name".to_owned());
        assert_eq!(
            value.start_plan().unwrap().unwrap().args,
            ["tunnel", "run", "safe-name"]
        );
    }
}
