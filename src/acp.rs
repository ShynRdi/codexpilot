use anyhow::{bail, Context, Result};
use serde_json::Value;

/// Bound native frames before parsing or placing them in the actor queue. The
/// limit is intentionally larger than normal prompts so bounded attachments
/// and tool metadata can pass without turning the daemon connection into an
/// unbounded memory sink.
pub const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_METHOD_BYTES: usize = 256;

pub fn encode(value: &Value) -> Result<String> {
    let text = serde_json::to_string(value).context("serialize protocol message")?;
    if text.len() > MAX_FRAME_BYTES {
        bail!("protocol message exceeds the {MAX_FRAME_BYTES}-byte safety limit");
    }
    Ok(text)
}

pub fn parse_frame(raw: &str) -> Result<Value> {
    if raw.len() > MAX_FRAME_BYTES {
        bail!("protocol message exceeds the {MAX_FRAME_BYTES}-byte safety limit");
    }
    let value: Value = serde_json::from_str(raw).context("invalid JSON from daemon")?;
    let object = value
        .as_object()
        .context("JSON-RPC message must be an object")?;
    if let Some(method) = object.get("method") {
        let method = method
            .as_str()
            .filter(|value| !value.is_empty())
            .context("JSON-RPC method must be a non-empty string")?;
        if method.len() > MAX_METHOD_BYTES {
            bail!("JSON-RPC method exceeds the safety limit");
        }
        return Ok(value);
    }
    let id = object.get("id").context("JSON-RPC response has no id")?;
    if !id.is_u64() && !id.is_i64() && !id.is_string() {
        bail!("JSON-RPC response id must be a string or integer");
    }
    let has_result = object.contains_key("result");
    let has_error = object.contains_key("error");
    if has_result == has_error {
        bail!("JSON-RPC response must contain exactly one of result or error");
    }
    if id.as_u64() == Some(0) {
        bail!("JSON-RPC response id must be positive");
    }
    Ok(value)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NegotiatedProtocol {
    pub provider_id: String,
    pub protocol: String,
    pub version: String,
}

pub fn negotiate(
    provider_id: &str,
    protocol: &str,
    version: &str,
    supported_protocol: &str,
    supported_version: &str,
) -> Result<NegotiatedProtocol> {
    if provider_id.trim().is_empty()
        || protocol != supported_protocol
        || version != supported_version
    {
        bail!("provider protocol negotiation failed closed");
    }
    Ok(NegotiatedProtocol {
        provider_id: provider_id.to_owned(),
        protocol: protocol.to_owned(),
        version: version.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_require_rpc_shape_and_have_a_bound() {
        assert!(parse_frame(r#"{"method":"event","params":{}}"#).is_ok());
        assert!(parse_frame(r#"{"id":1,"result":{}}"#).is_ok());
        assert!(parse_frame(r#"{"id":1,"result":{},"error":{}}"#).is_err());
        assert!(parse_frame(&"x".repeat(MAX_FRAME_BYTES + 1)).is_err());
    }

    #[test]
    fn negotiation_is_exact_and_fail_closed() {
        let value = negotiate("codex", "json-rpc", "0.173.0", "json-rpc", "0.173.0").unwrap();
        assert_eq!(value.provider_id, "codex");
        assert!(negotiate("codex", "json-rpc", "0.174.0", "json-rpc", "0.173.0").is_err());
    }
}
