use super::{command_available, ConnectivityProvider, ProviderPlan};
use crate::connectivity::config::ConnectionConfig;
use anyhow::Result;

pub struct Tailscale;
impl ConnectivityProvider for Tailscale {
    fn id(&self) -> &'static str {
        "tailscale"
    }
    fn detect(&self) -> bool {
        command_available("tailscale")
    }
    fn prerequisites(&self, _config: &ConnectionConfig) -> Result<Vec<String>> {
        Ok(if self.detect() {
            Vec::new()
        } else {
            vec!["tailscale executable is not installed".to_owned()]
        })
    }
    fn plan(&self, config: &ConnectionConfig, start: bool) -> Result<Option<ProviderPlan>> {
        let port = config
            .backend_bind
            .rsplit(':')
            .next()
            .unwrap_or("8787")
            .to_owned();
        let public = config.provider_id == "tailscale-funnel";
        let command = if public { "funnel" } else { "serve" };
        let args = if start {
            vec![command.to_owned(), "--bg".to_owned(), port]
        } else {
            vec![command.to_owned(), "off".to_owned()]
        };
        Ok(Some(ProviderPlan {
            program: "tailscale".to_owned(),
            args,
        }))
    }
}
