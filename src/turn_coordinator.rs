use anyhow::{bail, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::Arc;

use crate::universal::{TurnReservation, UniversalStore};

/// The durable boundary for remotely initiated universal turns.
///
/// This type deliberately owns only persistence and reservation. Runtime
/// adapters are dispatched by the server after `reserve`, so no native
/// operation can happen before the request, user message and initial event
/// are committed.
#[derive(Clone)]
pub struct TurnCoordinator {
    store: Arc<UniversalStore>,
}

impl TurnCoordinator {
    pub fn new(store: Arc<UniversalStore>) -> Self {
        Self { store }
    }

    pub fn store(&self) -> &Arc<UniversalStore> {
        &self.store
    }

    pub fn reserve(
        &self,
        session_id: &str,
        client_request_id: &str,
        text: &str,
        attachments: &[Value],
    ) -> Result<(TurnReservation, Value)> {
        if client_request_id.trim().is_empty() || client_request_id.len() > 256 {
            bail!("clientRequestId is invalid")
        }
        if text.trim().is_empty() || text.len() > 65_536 {
            bail!("turn text is invalid")
        }
        if !attachments.is_empty() {
            bail!("attachments are not supported by the managed ACP coordinator")
        }
        let fingerprint = request_fingerprint(text, attachments)?;
        self.store
            .reserve_turn(session_id, client_request_id, &fingerprint, text)
    }
}

fn request_fingerprint(text: &str, attachments: &[Value]) -> Result<String> {
    let payload = serde_json::to_vec(&serde_json::json!({
        "text": text,
        "attachments": attachments,
    }))?;
    let mut digest = Sha256::new();
    digest.update(payload);
    Ok(format!("{:x}", digest.finalize()))
}
