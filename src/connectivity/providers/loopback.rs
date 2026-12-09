use super::{ConnectivityProvider, ProviderPlan};
use crate::connectivity::config::ConnectionConfig;
use anyhow::Result;

pub struct Loopback;
impl ConnectivityProvider for Loopback {
    fn id(&self) -> &'static str {
        "loopback"
    }
    fn detect(&self) -> bool {
        true
    }
    fn prerequisites(&self, _config: &ConnectionConfig) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    fn plan(&self, _config: &ConnectionConfig, _start: bool) -> Result<Option<ProviderPlan>> {
        Ok(None)
    }
}
