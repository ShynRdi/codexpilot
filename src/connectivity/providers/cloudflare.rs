use super::{command_available, ConnectivityProvider, ProviderPlan};
use crate::connectivity::config::ConnectionConfig;
use anyhow::Result;

pub struct Cloudflare;
impl ConnectivityProvider for Cloudflare {
    fn id(&self) -> &'static str {
        "cloudflare"
    }
    fn detect(&self) -> bool {
        command_available("cloudflared")
    }
    fn prerequisites(&self, config: &ConnectionConfig) -> Result<Vec<String>> {
        Ok(if !self.detect() {
            vec!["cloudflared executable is not installed".to_owned()]
        } else if config.resource_id.is_none() {
            vec!["an owned Cloudflare tunnel resourceId is required".to_owned()]
        } else {
            Vec::new()
        })
    }
    fn plan(&self, config: &ConnectionConfig, start: bool) -> Result<Option<ProviderPlan>> {
        if !start {
            return Ok(None);
        }
        let resource = config.resource_id.clone().unwrap_or_default();
        Ok(Some(ProviderPlan {
            program: "cloudflared".to_owned(),
            args: vec![
                "tunnel".to_owned(),
                "--no-autoupdate".to_owned(),
                "run".to_owned(),
                resource,
            ],
        }))
    }
}
