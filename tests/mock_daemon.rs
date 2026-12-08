#![cfg(unix)]

use codexpilot::Client;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::net::UnixListener;
use tokio_tungstenite::{accept_async, tungstenite::Message};

fn socket_path(label: &str) -> PathBuf {
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("cp-{label}-{}-{suffix}.sock", std::process::id()))
}

async fn handshake(ws: &mut tokio_tungstenite::WebSocketStream<tokio::net::UnixStream>) {
    let first = ws.next().await.unwrap().unwrap();
    let Message::Text(raw) = first else {
        panic!("expected initialize")
    };
    let initialize: Value = serde_json::from_str(raw.as_str()).unwrap();
    assert_eq!(initialize["method"], "initialize");
    ws.send(Message::Text(
        json!({"id": initialize["id"], "result": {"userAgent": "mock"}})
            .to_string()
            .into(),
    ))
    .await
    .unwrap();
    let second = ws.next().await.unwrap().unwrap();
    let Message::Text(raw) = second else {
        panic!("expected initialized")
    };
    let initialized: Value = serde_json::from_str(raw.as_str()).unwrap();
    assert_eq!(initialized["method"], "initialized");
}

fn request_method(message: &Value) -> &str {
    message["method"].as_str().unwrap()
}

async fn send_result(
    ws: &mut tokio_tungstenite::WebSocketStream<tokio::net::UnixStream>,
    request: &Value,
    result: Value,
) {
    ws.send(Message::Text(
        json!({"id": request["id"], "result": result})
            .to_string()
            .into(),
    ))
    .await
    .unwrap();
}

#[tokio::test]
async fn concurrent_requests_are_correlated_and_notifications_interleave() {
    let path = socket_path("concurrent");
    let listener = UnixListener::bind(&path).unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = accept_async(stream).await.unwrap();
        handshake(&mut ws).await;
        let first: Value = match ws.next().await.unwrap().unwrap() {
            Message::Text(raw) => serde_json::from_str(raw.as_str()).unwrap(),
            message => panic!("unexpected message: {message:?}"),
        };
        let second: Value = match ws.next().await.unwrap().unwrap() {
            Message::Text(raw) => serde_json::from_str(raw.as_str()).unwrap(),
            message => panic!("unexpected message: {message:?}"),
        };
        let mut loaded = None;
        let mut history = None;
        for request in [&first, &second] {
            match request_method(request) {
                "thread/loaded/list" => loaded = Some(request),
                "thread/turns/list" => history = Some(request),
                method => panic!("unexpected method {method}"),
            }
        }
        ws.send(Message::Text(json!({"method":"thread/status/changed","params":{"threadId":"other","status":{"type":"idle"}}}).to_string().into())).await.unwrap();
        send_result(
            &mut ws,
            history.unwrap(),
            json!({"data":[{"id":"turn-a"}],"nextCursor":null}),
        )
        .await;
        send_result(
            &mut ws,
            loaded.unwrap(),
            json!({"data":["thread-a"],"nextCursor":null}),
        )
        .await;
        while let Some(Ok(message)) = ws.next().await {
            if matches!(message, Message::Close(_)) {
                break;
            }
        }
    });
    let client = Client::connect(&path).await.unwrap();
    let mut events = client.events();
    let (loaded, history) = tokio::join!(client.loaded(), client.history("thread-a"));
    assert_eq!(
        loaded.unwrap().into_iter().collect::<Vec<_>>(),
        vec!["thread-a"]
    );
    assert_eq!(history.unwrap()[0]["id"], "turn-a");
    assert_eq!(events.recv().await.unwrap()["params"]["threadId"], "other");
    client.disconnect().await.unwrap();
    server.await.unwrap();
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn pagination_cursor_loop_fails_closed() {
    let path = socket_path("cursor");
    let listener = UnixListener::bind(&path).unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = accept_async(stream).await.unwrap();
        handshake(&mut ws).await;
        for _ in 0..2 {
            let request: Value = match ws.next().await.unwrap().unwrap() {
                Message::Text(raw) => serde_json::from_str(raw.as_str()).unwrap(),
                message => panic!("unexpected message: {message:?}"),
            };
            assert_eq!(request_method(&request), "thread/loaded/list");
            send_result(
                &mut ws,
                &request,
                json!({"data":["thread-a"],"nextCursor":"same"}),
            )
            .await;
        }
        while let Some(Ok(message)) = ws.next().await {
            if matches!(message, Message::Close(_)) {
                break;
            }
        }
    });
    let client = Client::connect(&path).await.unwrap();
    assert!(client.loaded().await.is_err());
    client.disconnect().await.unwrap();
    server.await.unwrap();
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn rpc_errors_and_identity_mismatches_are_returned_without_retry() {
    let path = socket_path("errors");
    let listener = UnixListener::bind(&path).unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = accept_async(stream).await.unwrap();
        handshake(&mut ws).await;
        for _ in 0..2 {
            let request: Value = match ws.next().await.unwrap().unwrap() {
                Message::Text(raw) => serde_json::from_str(raw.as_str()).unwrap(),
                message => panic!("unexpected message: {message:?}"),
            };
            assert_eq!(request_method(&request), "thread/read");
            if request["params"]["threadId"] == "bad-error" {
                ws.send(Message::Text(
                    json!({"id":request["id"],"error":{"code":-32600,"message":"rejected"}})
                        .to_string()
                        .into(),
                ))
                .await
                .unwrap();
            } else {
                send_result(
                    &mut ws,
                    &request,
                    json!({"thread":{"id":"different","status":{"type":"idle"}}}),
                )
                .await;
            }
        }
        while let Some(Ok(message)) = ws.next().await {
            if matches!(message, Message::Close(_)) {
                break;
            }
        }
    });
    let client = Client::connect(&path).await.unwrap();
    assert!(client.read("bad-error").await.is_err());
    assert!(client.read("bad-identity").await.is_err());
    client.disconnect().await.unwrap();
    server.await.unwrap();
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn uncertain_mutation_is_not_retried() {
    let path = socket_path("no-retry");
    let listener = UnixListener::bind(&path).unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = accept_async(stream).await.unwrap();
        handshake(&mut ws).await;
        let request: Value = match ws.next().await.unwrap().unwrap() {
            Message::Text(raw) => serde_json::from_str(raw.as_str()).unwrap(),
            message => panic!("unexpected message: {message:?}"),
        };
        assert_eq!(request_method(&request), "thread/start");
        ws.send(Message::Text(
            json!({"id":request["id"],"error":{"code":-32603,"message":"unknown outcome"}})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
        if let Ok(Some(Ok(Message::Text(raw)))) =
            tokio::time::timeout(std::time::Duration::from_millis(100), ws.next()).await
        {
            panic!("unexpected retry: {raw}");
        }
    });
    let client = Client::connect(&path).await.unwrap();
    assert!(client.start_thread(None).await.is_err());
    client.disconnect().await.unwrap();
    server.await.unwrap();
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn server_requests_are_surfaced_without_automatic_approval() {
    let path = socket_path("approval");
    let listener = UnixListener::bind(&path).unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = accept_async(stream).await.unwrap();
        handshake(&mut ws).await;
        ws.send(Message::Text(
            json!({"id":9001,"method":"item/commandExecution/requestApproval","params":{"threadId":"thread-a"}})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
        if let Ok(Some(Ok(Message::Text(raw)))) =
            tokio::time::timeout(std::time::Duration::from_millis(100), ws.next()).await
        {
            panic!("server request was answered automatically: {raw}");
        }
    });
    let client = Client::connect(&path).await.unwrap();
    let mut events = client.events();
    let event = events.recv().await.unwrap();
    assert_eq!(event["method"], "item/commandExecution/requestApproval");
    assert_eq!(event["id"], 9001);
    client.disconnect().await.unwrap();
    server.await.unwrap();
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn lifecycle_supports_new_thread_and_rejects_stale_turn_actions() {
    let path = socket_path("lifecycle");
    let listener = UnixListener::bind(&path).unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = accept_async(stream).await.unwrap();
        handshake(&mut ws).await;
        while let Some(Ok(message)) = ws.next().await {
            let Message::Text(raw) = message else {
                continue;
            };
            let request: Value = serde_json::from_str(raw.as_str()).unwrap();
            match request_method(&request) {
                "thread/start" => {
                    send_result(
                        &mut ws,
                        &request,
                        json!({"thread":{"id":"new-thread","cwd":"/scratch"}}),
                    )
                    .await
                }
                "thread/loaded/list" => {
                    send_result(
                        &mut ws,
                        &request,
                        json!({"data":["thread-a"],"nextCursor":null}),
                    )
                    .await
                }
                "thread/read" => {
                    send_result(
                        &mut ws,
                        &request,
                        json!({"thread":{"id":"thread-a","status":{"type":"idle"}}}),
                    )
                    .await
                }
                "turn/start" => {
                    ws.send(Message::Text(json!({"method":"turn/started","params":{"threadId":"thread-a","turn":{"id":"turn-a"}}}).to_string().into())).await.unwrap();
                    send_result(&mut ws, &request, json!({"turn":{"id":"turn-a"}})).await;
                }
                "turn/steer" => {
                    assert_eq!(request["params"]["expectedTurnId"], "turn-a");
                    send_result(&mut ws, &request, json!({"turnId":"turn-a"})).await;
                }
                "turn/interrupt" => {
                    assert_eq!(request["params"]["turnId"], "turn-a");
                    send_result(&mut ws, &request, json!({})).await;
                }
                method => panic!("unexpected mutation method {method}"),
            }
        }
    });
    let client = Client::connect(&path).await.unwrap();
    assert_eq!(
        client
            .start_thread(Some(std::path::Path::new("/scratch")))
            .await
            .unwrap()["id"],
        "new-thread"
    );
    assert!(client.start_turn("thread-a", "hello").await.is_ok());
    assert!(client.steer("thread-a", "stale-turn", "no").await.is_err());
    assert!(client.steer("thread-a", "turn-a", "yes").await.is_ok());
    assert!(client.interrupt("thread-a", "turn-a").await.is_ok());
    client.disconnect().await.unwrap();
    server.await.unwrap();
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn malformed_transport_is_surfaced_and_disconnects() {
    let path = socket_path("malformed");
    let listener = UnixListener::bind(&path).unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = accept_async(stream).await.unwrap();
        handshake(&mut ws).await;
        ws.send(Message::Text("not-json".into())).await.unwrap();
        let _ = ws.next().await;
    });
    let client = Client::connect(&path).await.unwrap();
    let mut events = client.events();
    assert_eq!(
        events.recv().await.unwrap()["method"],
        "pilot/protocol-error"
    );
    assert_eq!(events.recv().await.unwrap()["method"], "pilot/disconnected");
    assert!(client.loaded().await.is_err());
    server.await.unwrap();
    std::fs::remove_file(path).unwrap();
}
