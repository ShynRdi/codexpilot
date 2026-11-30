use codexpilot::Client;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::net::UnixListener;
use tokio_tungstenite::{accept_async, tungstenite::Message};

fn socket_path() -> PathBuf {
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("cp-{}-{suffix}.sock", std::process::id()))
}
#[tokio::test]
async fn handshake_pagination_and_task_events() {
    let path = socket_path();
    let listener = UnixListener::bind(&path).unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = accept_async(stream).await.unwrap();
        let mut initialized = false;
        while let Some(Ok(Message::Text(raw))) = ws.next().await {
            let msg: Value = serde_json::from_str(raw.as_str()).unwrap();
            let method = msg["method"].as_str().unwrap();
            if method == "initialized" {
                initialized = true;
                continue;
            }
            let id = msg["id"].clone();
            let result = match method {
                "initialize" => json!({"userAgent":"mock"}),
                _ if !initialized => panic!("RPC before handshake"),
                "thread/loaded/list" => json!({"data":["a","b"]}),
                "thread/list" if msg["params"]["cursor"].is_null() => {
                    json!({"data":[{"id":"a","cwd":"/p"}],"nextCursor":"next"})
                }
                "thread/list" => json!({"data":[{"id":"b","cwd":"/p"}],"nextCursor":null}),
                "thread/read" => {
                    json!({"thread":{"id":msg["params"]["threadId"],"status":{"type":"idle"}}})
                }
                "thread/resume" => json!({"thread":{"id":"a"}}),
                "thread/turns/list" => json!({"data":[{"id":"t0"}],"nextCursor":null}),
                "turn/start" => {
                    ws.send(Message::Text(json!({"method":"turn/started","params":{"threadId":"a","turn":{"id":"t1"}}}).to_string().into())).await.unwrap();
                    json!({"turn":{"id":"t1"}})
                }
                "turn/steer" => {
                    assert_eq!(msg["params"]["expectedTurnId"], "t1");
                    json!({"turnId":"t1"})
                }
                "turn/interrupt" => {
                    assert_eq!(msg["params"]["turnId"], "t1");
                    json!({})
                }
                _ => panic!("unexpected method {method}"),
            };
            ws.send(Message::Text(
                json!({"id":id,"result":result}).to_string().into(),
            ))
            .await
            .unwrap();
        }
    });
    let client = Client::connect(&path).await.unwrap();
    let snapshot = client.sessions().await.unwrap();
    assert_eq!(snapshot["workspaces"]["/p"].as_array().unwrap().len(), 2);
    assert_eq!(client.history("a").await.unwrap().len(), 1);
    assert!(client.attach_loaded("not-loaded").await.is_err());
    let mut events = client.events();
    client.attach_loaded("a").await.unwrap();
    assert_eq!(
        client.start_turn("a", "hello").await.unwrap()["turn"]["id"],
        "t1"
    );
    assert_eq!(events.recv().await.unwrap()["method"], "turn/started");
    client.steer("a", "t1", "change").await.unwrap();
    client.interrupt("a", "t1").await.unwrap();
    drop(client);
    tokio::time::timeout(std::time::Duration::from_secs(2), server)
        .await
        .unwrap()
        .unwrap();
    std::fs::remove_file(path).unwrap();
}
