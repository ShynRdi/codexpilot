use super::{ConnectivityProvider, ProviderPlan};
use crate::connectivity::config::ConnectionConfig;
use anyhow::Result;

pub struct ReverseProxy;
impl ConnectivityProvider for ReverseProxy {
    fn id(&self) -> &'static str {
        "reverse-proxy"
    }
    fn detect(&self) -> bool {
        true
    }
    fn prerequisites(&self, config: &ConnectionConfig) -> Result<Vec<String>> {
        Ok(if config.external_endpoint.is_none() {
            vec!["configured HTTPS reverse-proxy origin is required".to_owned()]
        } else {
            Vec::new()
        })
    }
    fn plan(&self, _config: &ConnectionConfig, _start: bool) -> Result<Option<ProviderPlan>> {
        Ok(None)
    }
}
