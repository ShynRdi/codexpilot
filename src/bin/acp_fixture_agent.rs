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
    let mut session_number = 0u32;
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
                        json!({"jsonrpc":"2.0","id":id,"result":{"protocolVersion":1,"agentInfo":{"name":"codexpilot-fixture","version":"1"},"agentCapabilities":{"loadSession":true}}}),
                    );
                }
            }
            "session/new" => {
                session_number += 1;
                if let Some(id) = id {
                    send(
                        json!({"jsonrpc":"2.0","id":id,"result":{"sessionId":format!("fixture-session-{session_number}")}}),
                    );
                }
            }
            "session/load" => {
                if let Some(id) = id {
                    send(
                        json!({"jsonrpc":"2.0","id":id,"result":{"sessionId":message["params"]["sessionId"]}}),
                    );
                }
            }
            "session/prompt" => {
                let session_id = message["params"]["sessionId"].clone();
                send(
                    json!({"jsonrpc":"2.0","id":77,"method":"session/request_permission","params":{"sessionId":session_id,"toolCall":{"toolCallId":"fixture-call","title":"Fixture tool"},"options":[{"optionId":"reject","name":"Reject","kind":"reject_once"}]}}),
                );
                let _ = lines.next();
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
