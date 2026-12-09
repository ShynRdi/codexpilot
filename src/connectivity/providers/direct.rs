use super::{ConnectivityProvider, ProviderPlan};
use crate::connectivity::config::ConnectionConfig;
use anyhow::Result;

pub struct Direct;
impl ConnectivityProvider for Direct {
    fn id(&self) -> &'static str {
        "direct"
    }
    fn detect(&self) -> bool {
        true
    }
    fn prerequisites(&self, config: &ConnectionConfig) -> Result<Vec<String>> {
        Ok(if config.external_endpoint.is_none() {
            vec!["a verified HTTPS external endpoint is required".to_owned()]
        } else {
            Vec::new()
        })
    }
    fn plan(&self, _config: &ConnectionConfig, _start: bool) -> Result<Option<ProviderPlan>> {
        Ok(None)
    }
}
