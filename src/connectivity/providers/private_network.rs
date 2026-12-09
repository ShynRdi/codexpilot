use super::{ConnectivityProvider, ProviderPlan};
use crate::connectivity::config::ConnectionConfig;
use anyhow::Result;

pub struct PrivateNetwork;
impl ConnectivityProvider for PrivateNetwork {
    fn id(&self) -> &'static str {
        "private-network"
    }
    fn detect(&self) -> bool {
        true
    }
    fn prerequisites(&self, config: &ConnectionConfig) -> Result<Vec<String>> {
        Ok(if config.external_endpoint.is_none() {
            vec!["select an existing VPN or LAN HTTPS endpoint".to_owned()]
        } else {
            Vec::new()
        })
    }
    fn plan(&self, _config: &ConnectionConfig, _start: bool) -> Result<Option<ProviderPlan>> {
        Ok(None)
    }
}
