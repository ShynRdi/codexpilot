use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::process::Child;

#[derive(Clone, Default)]
pub struct ProcessSupervisor {
    children: Arc<Mutex<HashMap<String, Child>>>,
}

impl ProcessSupervisor {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn insert(&self, resource_id: String, child: Child) {
        if let Ok(mut children) = self.children.lock() {
            children.insert(resource_id, child);
        }
    }
    pub async fn stop(&self, resource_id: &str) -> anyhow::Result<bool> {
        let mut child = self
            .children
            .lock()
            .map_err(|_| anyhow::anyhow!("connectivity supervisor unavailable"))?
            .remove(resource_id);
        if let Some(ref mut child) = child {
            child.kill().await?;
            let _ = child.wait().await;
            return Ok(true);
        }
        Ok(false)
    }
}
