use super::config::ConnectionConfig;
use anyhow::Result;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderPlan {
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderReport {
    pub provider_id: String,
    pub state: String,
    pub endpoint: Option<String>,
    pub prerequisite: Option<String>,
}

pub trait ConnectivityProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn detect(&self) -> bool;
    fn prerequisites(&self, config: &ConnectionConfig) -> Result<Vec<String>>;
    fn plan(&self, config: &ConnectionConfig, start: bool) -> Result<Option<ProviderPlan>>;
    fn apply(&self, _config: &ConnectionConfig) -> Result<()> {
        Ok(())
    }
    fn start(&self, config: &ConnectionConfig) -> Result<Option<ProviderPlan>> {
        self.plan(config, true)
    }
    fn stop(&self, config: &ConnectionConfig) -> Result<Option<ProviderPlan>> {
        self.plan(config, false)
    }
    fn status(&self, config: &ConnectionConfig) -> Result<ProviderReport> {
        Ok(ProviderReport {
            provider_id: self.id().to_owned(),
            state: config.verification_state.clone().into(),
            endpoint: config.external_endpoint.clone(),
            prerequisite: self.prerequisites(config)?.into_iter().next(),
        })
    }
    fn endpoint(&self, config: &ConnectionConfig) -> Option<String> {
        config.external_endpoint.clone()
    }
    fn verify(&self, config: &ConnectionConfig) -> Result<ProviderReport> {
        self.status(config)
    }
    fn rollback(&self, _config: &ConnectionConfig) -> Result<()> {
        Ok(())
    }
}

pub(crate) fn command_available(program: &str) -> bool {
    std::process::Command::new(program)
        .arg("--version")
        .output()
        .is_ok()
}

pub mod cloudflare;
pub mod direct;
pub mod loopback;
pub mod private_network;
pub mod reverse_proxy;
pub mod tailscale;

pub fn all() -> Vec<Box<dyn ConnectivityProvider>> {
    vec![
        Box::new(loopback::Loopback),
        Box::new(tailscale::Tailscale),
        Box::new(cloudflare::Cloudflare),
        Box::new(direct::Direct),
        Box::new(private_network::PrivateNetwork),
        Box::new(reverse_proxy::ReverseProxy),
    ]
}
