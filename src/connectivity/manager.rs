use super::{
    config::{load, save, ConnectionConfig, ManagedResource, ProcessOwnership, VerificationState},
    providers::{all, ConnectivityProvider, ProviderPlan},
    supervisor::ProcessSupervisor,
};
use anyhow::{bail, Context, Result};
use std::path::PathBuf;

pub type CommandPlan = ProviderPlan;

#[derive(Clone, Debug)]
pub struct ProviderStatus {
    pub state: String,
    pub prerequisites: Vec<String>,
    pub endpoint: Option<String>,
}

pub struct ConnectionManager {
    path: PathBuf,
    supervisor: ProcessSupervisor,
}
impl ConnectionManager {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            supervisor: ProcessSupervisor::new(),
        }
    }
    pub fn load(&self) -> Result<Option<ConnectionConfig>> {
        load(&self.path)
    }
    pub fn save(&self, config: &ConnectionConfig) -> Result<()> {
        save(&self.path, config)
    }
    pub fn apply(&self, config: &ConnectionConfig) -> Result<()> {
        config.validate()?;
        let previous = self.load()?;
        let provider = provider_for(config)?;
        if let Err(error) = provider.apply(config) {
            let _ = provider.rollback(config);
            return Err(error);
        }
        if let Err(error) = self.save(config) {
            let _ = provider.rollback(config);
            if let Some(previous) = previous.as_ref() {
                let _ = self.save(previous);
            }
            return Err(error);
        }
        Ok(())
    }
    pub fn switch(&self, config: &ConnectionConfig) -> Result<()> {
        // Apply validates and persists the new provider atomically. The old
        // provider is intentionally left untouched until its scoped resource
        // can be stopped explicitly by the operator.
        self.apply(config)
    }
    pub fn status(&self) -> Result<ProviderStatus> {
        let Some(config) = self.load()? else {
            return Ok(ProviderStatus {
                state: "not_configured".to_owned(),
                prerequisites: Vec::new(),
                endpoint: None,
            });
        };
        let provider = provider_for(&config)?;
        let prerequisites = provider.prerequisites(&config)?;
        let report = provider.status(&config)?;
        Ok(ProviderStatus {
            state: if prerequisites.is_empty() {
                report.state
            } else {
                "blocked".to_owned()
            },
            prerequisites,
            endpoint: report.endpoint,
        })
    }
    pub async fn start(&self) -> Result<ProviderStatus> {
        let mut config = self.load()?.context("no connection setup found")?;
        let provider = provider_for(&config)?;
        let prerequisites = provider.prerequisites(&config)?;
        if !prerequisites.is_empty() {
            bail!(
                "connection prerequisites are not met: {}",
                prerequisites.join("; ")
            );
        }
        config.verification_state = VerificationState::Starting;
        self.save(&config)?;
        let plan = match provider.start(&config) {
            Ok(plan) => plan,
            Err(error) => {
                config.verification_state = VerificationState::Degraded;
                let _ = self.save(&config);
                return Err(error);
            }
        };
        if let Some(plan) = plan {
            let child = match tokio::process::Command::new(&plan.program)
                .args(&plan.args)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .with_context(|| format!("start {}", plan.program))
            {
                Ok(child) => child,
                Err(error) => {
                    config.verification_state = VerificationState::Degraded;
                    let _ = self.save(&config);
                    return Err(error);
                }
            };
            let resource = config
                .resource_id
                .clone()
                .unwrap_or_else(|| config.provider_id.clone());
            let ownership =
                match self
                    .supervisor
                    .insert(resource.clone(), child, &plan.program, &plan.args)
                {
                    Ok(ownership) => ownership,
                    Err(error) => {
                        config.verification_state = VerificationState::Degraded;
                        let _ = self.save(&config);
                        return Err(error);
                    }
                };
            upsert_managed_process(&mut config, &resource, ownership);
            if let Err(error) = self.save(&config) {
                let _ = self.supervisor.stop(&resource).await;
                return Err(error);
            }
        }
        config.verification_state = VerificationState::Running;
        config.last_verified_at = Some(unix_now());
        self.save(&config)?;
        self.status()
    }
    pub async fn stop(&self) -> Result<ProviderStatus> {
        let mut config = self.load()?.context("no connection setup found")?;
        let resource = config
            .resource_id
            .clone()
            .unwrap_or_else(|| config.provider_id.clone());
        let persisted_owner = config
            .managed_resources
            .iter()
            .find(|managed| managed.resource_id == resource)
            .and_then(|managed| managed.owner.clone());
        let stopped_in_process = self.supervisor.stop(&resource).await?;
        let stopped = if stopped_in_process {
            true
        } else if let Some(owner) = persisted_owner.as_ref() {
            self.supervisor.stop_owned(owner).await?
        } else {
            false
        };
        if !stopped {
            if let Some(plan) = provider_for(&config)?.stop(&config)? {
                run_plan(&plan).await?;
            } else {
                bail!("owned provider runtime is not active in this process; refusing to target an unrelated connector")
            }
        }
        config
            .managed_resources
            .retain(|managed| managed.resource_id != resource);
        config.verification_state = VerificationState::Stopped;
        self.save(&config)?;
        self.status()
    }
}

pub fn provider_for(config: &ConnectionConfig) -> Result<Box<dyn ConnectivityProvider>> {
    let id = config.provider_id.as_str();
    all()
        .into_iter()
        .find(|provider| match id {
            "tailscale-serve" | "tailscale-funnel" => provider.id() == "tailscale",
            "cloudflare-named-tunnel" | "quick-tunnel" => provider.id() == "cloudflare",
            "built-in-https" | "public-ip" | "ddns" => provider.id() == "direct",
            "existing-vpn" | "lan" => provider.id() == "private-network",
            _ => provider.id() == id,
        })
        .context("unsupported connection provider")
}

pub fn start_plan(config: &ConnectionConfig) -> Result<Option<CommandPlan>> {
    config.validate()?;
    provider_for(config)?.start(config)
}
pub fn stop_plan(config: &ConnectionConfig) -> Result<Option<CommandPlan>> {
    config.validate()?;
    provider_for(config)?.stop(config)
}
async fn run_plan(plan: &ProviderPlan) -> Result<()> {
    let status = tokio::process::Command::new(&plan.program)
        .args(&plan.args)
        .status()
        .await?;
    if !status.success() {
        bail!("{} exited with {status}", plan.program);
    }
    Ok(())
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_secs() as i64)
        .unwrap_or_default()
}

fn upsert_managed_process(
    config: &mut ConnectionConfig,
    resource_id: &str,
    owner: ProcessOwnership,
) {
    config
        .managed_resources
        .retain(|resource| resource.resource_id != resource_id);
    config.managed_resources.push(ManagedResource {
        resource_id: resource_id.to_owned(),
        kind: "owned-process".to_owned(),
        owner: Some(owner),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_switch_persists_only_after_validation() {
        let root = std::env::temp_dir().join(format!(
            "codexpilot-connectivity-manager-{}",
            std::process::id()
        ));
        let path = root.join("connections.json");
        std::fs::create_dir_all(&root).unwrap();
        let manager = ConnectionManager::new(&path);
        let loopback = ConnectionConfig::new(
            "loopback".to_owned(),
            "127.0.0.1:8787".to_owned(),
            None,
            None,
        );
        manager.apply(&loopback).unwrap();
        let reverse_proxy = ConnectionConfig::new(
            "reverse-proxy".to_owned(),
            "127.0.0.1:8787".to_owned(),
            Some("https://example.invalid".to_owned()),
            None,
        );
        manager.switch(&reverse_proxy).unwrap();
        assert_eq!(
            manager.load().unwrap().unwrap().provider_id,
            "reverse-proxy"
        );
        let _ = std::fs::remove_dir_all(root);
    }
}
