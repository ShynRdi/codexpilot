use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct NormalizedEvent {
    pub kind: &'static str,
    pub payload: Value,
    pub message_id: Option<String>,
    pub native_session_id: Option<String>,
}

pub fn normalize_acp(event: &Value) -> Option<NormalizedEvent> {
    let method = event.get("method")?.as_str()?;
    match method {
        "acp/request" if event["params"]["nativeMethod"] == "session/request_permission" => {
            let params = event["params"]["params"].clone();
            Some(NormalizedEvent {
                kind: "permission.requested",
                native_session_id: params["sessionId"].as_str().map(str::to_owned),
                payload: json!({
                    "requestId": event["params"]["requestId"],
                    "options": params["options"],
                    "toolCall": params["toolCall"],
                }),
                message_id: None,
            })
        }
        "session/update" => {
            let params = &event["params"];
            let update = &params["update"];
            let session_id = params["sessionId"].as_str().map(str::to_owned);
            match update["sessionUpdate"].as_str()? {
                "agent_message_chunk" => {
                    let content = update["content"].clone();
                    let text = content["text"].as_str()?;
                    Some(NormalizedEvent {
                        kind: "message.delta",
                        native_session_id: session_id,
                        message_id: content["messageId"].as_str().map(str::to_owned),
                        payload: json!({"content": content, "text": text}),
                    })
                }
                "tool_call" => {
                    let status = update["status"].as_str().unwrap_or("updated");
                    let kind = match status {
                        "completed" | "failed" => "tool.completed",
                        "started" | "pending" => "tool.started",
                        _ => "tool.updated",
                    };
                    Some(NormalizedEvent {
                        kind,
                        native_session_id: session_id,
                        message_id: None,
                        payload: update.clone(),
                    })
                }
                _ => None,
            }
        }
        "acp/disconnected" => Some(NormalizedEvent {
            kind: "connection.changed",
            native_session_id: None,
            message_id: None,
            payload: json!({"state":"disconnected"}),
        }),
        _ => None,
    }
}

pub fn envelope(
    session_id: &str,
    turn_id: Option<&str>,
    sequence: i64,
    kind: &str,
    payload: Value,
    timestamp: i64,
) -> Value {
    json!({
        "schemaVersion": 1,
        "sessionId": session_id,
        "turnId": turn_id,
        "sequence": sequence,
        "kind": kind,
        "timestamp": timestamp,
        "payload": payload,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_documented_acp_updates_without_forwarding_raw_frames() {
        let event = json!({
            "jsonrpc":"2.0",
            "method":"session/update",
            "params":{
                "sessionId":"native-1",
                "update":{
                    "sessionUpdate":"agent_message_chunk",
                    "content":{"type":"text","text":"hello"}
                }
            }
        });
        let normalized = normalize_acp(&event).unwrap();
        assert_eq!(normalized.kind, "message.delta");
        assert_eq!(normalized.native_session_id.as_deref(), Some("native-1"));
        assert_eq!(normalized.payload["text"], "hello");
    }

    #[test]
    fn ignores_unsupported_upstream_notifications() {
        assert!(normalize_acp(
            &json!({"method":"session/update","params":{"update":{"sessionUpdate":"unknown"}}})
        )
        .is_none());
    }
}
