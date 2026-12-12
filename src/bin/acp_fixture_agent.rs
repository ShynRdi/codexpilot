use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

fn send(value: Value) {
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{}", value).unwrap();
    stdout.flush().unwrap();
}

fn main() {
    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();
    while let Some(Ok(line)) = lines.next() {
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let method = message["method"].as_str().unwrap_or_default();
        let id = message.get("id").cloned();
        match method {
            "initialize" => {
                if let Some(id) = id {
                    send(
                        json!({"jsonrpc":"2.0","id":id,"result":{"protocolVersion":1,"agentInfo":{"name":"codexpilot-fixture","version":"1"},"agentCapabilities":{"loadSession":true,"sessionCapabilities":{"model":{"currentModel":"fixture-model","availableModels":[{"id":"fixture-model","name":"Fixture model"}]}},"promptCapabilities":{"contentTypes":["text"],"commands":[]}}}}),
                    );
                }
            }
            "session/new" => {
                if let Some(id) = id {
                    let mut entropy = [0_u8; 12];
                    getrandom::fill(&mut entropy).expect("fixture session randomness");
                    let suffix = entropy
                        .iter()
                        .map(|byte| format!("{byte:02x}"))
                        .collect::<String>();
                    send(
                        json!({"jsonrpc":"2.0","id":id,"result":{"sessionId":format!("fixture-session-{suffix}"),"models":{"currentModelId":"fixture-model","availableModels":[{"modelId":"fixture-model","name":"Fixture model"}]}}}),
                    );
                }
            }
            "session/load" => {
                if let Some(id) = id {
                    send(
                        json!({"jsonrpc":"2.0","id":id,"result":{"sessionId":message["params"]["sessionId"],"models":{"currentModelId":"fixture-model","availableModels":[{"modelId":"fixture-model","name":"Fixture model"}]}}}),
                    );
                }
            }
            "session/prompt" => {
                let session_id = message["params"]["sessionId"].clone();
                let prompt_text = message["params"]["prompt"][0]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                if let Some(id) = id.clone() {
                    let lower = prompt_text.to_ascii_lowercase();
                    if lower.contains("auth-error") {
                        send(
                            json!({"jsonrpc":"2.0","id":id,"error":{"code":-32001,"message":"authentication required: run the provider login command"}}),
                        );
                        continue;
                    }
                    if lower.contains("rate-limit") {
                        send(
                            json!({"jsonrpc":"2.0","id":id,"error":{"code":-32029,"message":"rate limit exceeded; retry-after=7"}}),
                        );
                        continue;
                    }
                    if lower.contains("failed-turn") {
                        send(
                            json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":"fixture provider failed this turn"}}),
                        );
                        continue;
                    }
                }
                if prompt_text.to_ascii_lowercase().contains("long-running") {
                    let cancelled = lines
                        .next()
                        .and_then(Result::ok)
                        .and_then(|line| serde_json::from_str::<Value>(&line).ok())
                        .is_some_and(|value| value["method"] == "session/cancel");
                    if let Some(id) = id {
                        send(
                            json!({"jsonrpc":"2.0","id":id,"result":{"stopReason":if cancelled {"cancelled"} else {"unknown"}}}),
                        );
                    }
                    continue;
                }
                send(
                    json!({"jsonrpc":"2.0","id":77,"method":"session/request_permission","params":{"sessionId":session_id,"toolCall":{"toolCallId":"fixture-call","title":"Fixture tool"},"options":[{"optionId":"reject","name":"Reject","kind":"reject_once"}]}}),
                );
                let cancelled = lines
                    .next()
                    .and_then(Result::ok)
                    .and_then(|line| serde_json::from_str::<Value>(&line).ok())
                    .is_some_and(|value| value["method"] == "session/cancel");
                if cancelled {
                    if let Some(id) = id {
                        send(json!({"jsonrpc":"2.0","id":id,"result":{"stopReason":"cancelled"}}));
                    }
                    continue;
                }
                send(
                    json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session_id,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"fixture-stream"}}}}),
                );
                send(
                    json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session_id,"update":{"sessionUpdate":"tool_call","toolCallId":"fixture-call","status":"completed"}}}),
                );
                if let Some(id) = id {
                    send(json!({"jsonrpc":"2.0","id":id,"result":{"stopReason":"end_turn"}}));
                }
            }
            "session/cancel" => {
                let session_id = message["params"]["sessionId"].clone();
                send(
                    json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session_id,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"cancelled"}}}}),
                );
            }
            _ => {
                if let Some(id) = id {
                    send(
                        json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"unsupported fixture method"}}),
                    );
                }
            }
        }
    }
}
