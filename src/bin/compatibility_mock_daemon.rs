#[cfg(unix)]
use anyhow::{Context, Result};
#[cfg(unix)]
use futures_util::{SinkExt, StreamExt};
#[cfg(unix)]
use serde_json::{json, Value};
#[cfg(unix)]
use std::{env, fs, path::PathBuf, process};
#[cfg(unix)]
use tokio::net::UnixListener;
#[cfg(unix)]
use tokio_tungstenite::{accept_async, tungstenite::Message};

#[cfg(unix)]
#[tokio::main]
async fn main() -> Result<()> {
    let socket = env::args().nth(1).context("socket path required")?;
    let path = PathBuf::from(&socket);
    let _ = fs::remove_file(&path);
    let listener = UnixListener::bind(&path)?;
    eprintln!("mock_daemon_ready={socket}");
    let (stream, _) = listener.accept().await?;
    let mut ws = accept_async(stream).await?;
    while let Some(message) = ws.next().await {
        let Message::Text(text) = message? else {
            continue;
        };
        let request: Value = serde_json::from_str(&text)?;
        let Some(method) = request.get("method").and_then(Value::as_str) else {
            continue;
        };
        eprintln!("mock_request_method={method}");
        let id = request.get("id").cloned();
        if let Some(id) = id {
            let params = request.get("params").unwrap_or(&Value::Null);
            let mut result = response(method, params);
            if method == "turn/start" && params_text(params).contains("UNCERTAIN_NATIVE") {
                result = json!({"turn": {}});
            }
            if method == "turn/start" && result["turn"]["id"].is_string() {
                result["turn"]["id"] = json!(format!(
                    "turn-test-{}-{}",
                    process::id(),
                    id.as_u64().unwrap_or_default()
                ));
            }
            ws.send(Message::Text(
                json!({"id": id, "result": result}).to_string().into(),
            ))
            .await?;
        }
        if method == "turn/start" {
            let params = request.get("params").unwrap_or(&Value::Null);
            let text = params_text(params);
            let thread = params["threadId"].as_str().unwrap_or("thread-test");
            let turn_id = format!(
                "turn-test-{}-{}",
                process::id(),
                request["id"].as_u64().unwrap_or_default()
            );
            if text.contains("UNCERTAIN_NATIVE") {
                continue;
            }
            let event = json!({"method":"turn/started","params":{"threadId":thread,"turnId":turn_id,"turn":{"id":turn_id,"threadId":thread}}});
            ws.send(Message::Text(event.to_string().into())).await?;
            if text.contains("DISCONNECT_NATIVE") {
                return Ok(());
            }
            if text.contains("FAIL_NATIVE") {
                let failed = json!({"method":"turn/failed","params":{"turn":{"id":turn_id,"threadId":thread,"status":"failed"}}});
                ws.send(Message::Text(failed.to_string().into())).await?;
                continue;
            }
            let usage = json!({"method":"thread/tokenUsage/updated","params":{"threadId":thread,"turnId":turn_id,"tokenUsage":{"modelContextWindow":128000,"last":{"inputTokens":3,"outputTokens":2,"cachedInputTokens":0,"cacheWriteInputTokens":0,"reasoningOutputTokens":0,"totalTokens":5},"total":{"inputTokens":3,"outputTokens":2,"cachedInputTokens":0,"cacheWriteInputTokens":0,"reasoningOutputTokens":0,"totalTokens":5}}}});
            ws.send(Message::Text(usage.to_string().into())).await?;
            let completed = json!({"method":"turn/completed","params":{"turn":{"id":turn_id,"threadId":thread,"status":"completed"}}});
            ws.send(Message::Text(completed.to_string().into())).await?;
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn main() {}

#[cfg(unix)]
fn params_text(params: &Value) -> String {
    params["input"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["text"].as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(unix)]
fn response(method: &str, params: &Value) -> Value {
    match method {
        "initialize" => {
            json!({"serverInfo":{"name":"codexpilot-compatibility-mock","version":"0.173.0"}})
        }
        "thread/loaded/list" => json!({"data":["thread-test"]}),
        "thread/list" => {
            json!({"data":[{"id":"thread-test","cwd":"/tmp/codexpilot-compat-workspace","name":"Compatibility thread","status":{"type":"idle"}}]})
        }
        "thread/read" => {
            json!({"thread":{"id":params["threadId"],"cwd":"/tmp/codexpilot-compat-workspace","name":"Compatibility thread","status":{"type":"idle"}}})
        }
        "thread/turns/list" => json!({"data":[]}),
        "thread/start" => {
            json!({"thread":{"id":"thread-new","cwd":"/tmp/codexpilot-compat-workspace","status":{"type":"idle"}}})
        }
        "turn/start" => json!({"turn":{"id":"turn-test"}}),
        "model/list" => {
            json!({"data":[{"id":"gpt-5","model":"gpt-5","displayName":"Compatibility model","defaultReasoningEffort":"medium","supportedReasoningEfforts":[{"reasoningEffort":"medium","description":"Deterministic test effort"}]}]})
        }
        "account/rateLimits/read" => json!({"planType":"test","rateLimitsByLimitId":{}}),
        "account/usage/read" => json!({"dailyUsage":[],"lifetimeTokens":0}),
        "thread/goal/get" => json!({"goal":null}),
        "mcpServerStatus/list" | "skills/list" => json!({"data":[]}),
        "thread/settings/update"
        | "turn/settings/update"
        | "thread/name/set"
        | "thread/goal/set"
        | "thread/goal/clear"
        | "thread/compact/start"
        | "thread/archive"
        | "thread/unsubscribe"
        | "thread/fork"
        | "review/start" => json!({"ok":true}),
        "fs/readDirectory" => json!({"entries":[]}),
        "fs/readFile" => json!({"dataBase64":""}),
        _ => json!({}),
    }
}
