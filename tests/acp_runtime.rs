use codexpilot::{
    acp_runtime::{ManagedAcpConfig, ManagedAcpRuntime},
    agent::{SessionIdentity, SessionRouter},
};
use serde_json::json;
use std::{env, fs, path::PathBuf};

fn workspace(label: &str) -> PathBuf {
    let path = env::temp_dir().join(format!("codexpilot-acp-{label}-{}", std::process::id()));
    fs::create_dir_all(&path).unwrap();
    path
}

fn config(label: &str) -> ManagedAcpConfig {
    ManagedAcpConfig {
        provider_id: format!("fixture-{label}"),
        instance_id: format!("instance-{label}"),
        executable: PathBuf::from(env!("CARGO_BIN_EXE_acp_fixture_agent")),
        args: Vec::new(),
        cwd: workspace(label),
    }
}

async fn prompt_with_explicit_permission(
    runtime: ManagedAcpRuntime,
    session: String,
    text: &'static str,
) -> serde_json::Value {
    let mut events = runtime.events();
    let prompt_runtime = runtime.clone();
    let prompt_session = session.clone();
    let prompt =
        tokio::spawn(async move { prompt_runtime.prompt(&prompt_session, text).await.unwrap() });
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        tokio::pin!(prompt);
        loop {
            tokio::select! {
                result = &mut prompt => return result.unwrap(),
                event = events.recv() => {
                    let event = event.unwrap();
                    if event["method"] == "acp/request" {
                        runtime
                            .respond(
                                event["params"]["requestId"].clone(),
                                json!({"outcome":{"outcome":"selected","optionId":"reject"}}),
                            )
                            .await
                            .unwrap();
                    }
                }
            }
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn managed_acp_runs_initialize_session_stream_permission_and_cancel() {
    let runtime = ManagedAcpRuntime::spawn(config("lifecycle")).await.unwrap();
    let initialized = runtime.initialize().await.unwrap();
    assert_eq!(initialized["protocolVersion"], 1);
    let session = runtime.new_session(&workspace("session")).await.unwrap();
    let mut events = runtime.events();
    let prompt_runtime = runtime.clone();
    let prompt_session = session.clone();
    let prompt = tokio::spawn(async move {
        prompt_runtime
            .prompt(&prompt_session, "hello fixture")
            .await
            .unwrap()
    });
    let mut saw_stream = false;
    let mut saw_tool = false;
    for _ in 0..5 {
        let event = tokio::time::timeout(std::time::Duration::from_secs(30), events.recv())
            .await
            .unwrap()
            .unwrap();
        if event["method"] == "acp/request" {
            assert_eq!(
                event["params"]["nativeMethod"],
                "session/request_permission"
            );
            runtime
                .respond(
                    event["params"]["requestId"].clone(),
                    json!({"outcome":{"outcome":"selected","optionId":"reject"}}),
                )
                .await
                .unwrap();
        }
        if event["method"] == "session/update"
            && event["params"]["update"]["sessionUpdate"] == "agent_message_chunk"
        {
            saw_stream = true;
        }
        if event["method"] == "session/update"
            && event["params"]["update"]["sessionUpdate"] == "tool_call"
        {
            saw_tool = true;
        }
        if saw_stream && saw_tool {
            break;
        }
    }
    assert_eq!(prompt.await.unwrap()["stopReason"], "end_turn");
    assert!(saw_stream && saw_tool);
    runtime.cancel(&session).await.unwrap();
    runtime.shutdown().await.unwrap();
}

#[tokio::test]
async fn router_keeps_simultaneous_provider_sessions_isolated() {
    let left = ManagedAcpRuntime::spawn(config("left")).await.unwrap();
    let right = ManagedAcpRuntime::spawn(config("right")).await.unwrap();
    left.initialize().await.unwrap();
    right.initialize().await.unwrap();
    let left_session = left.new_session(&workspace("left-session")).await.unwrap();
    let right_session = right
        .new_session(&workspace("right-session"))
        .await
        .unwrap();
    let router = SessionRouter::default();
    let left_id = router.register(left.clone(), &left_session).unwrap();
    let right_id = router.register(right.clone(), &right_session).unwrap();
    assert_ne!(left_id, right_id);
    assert!(router
        .route(&SessionIdentity {
            provider_id: left_id.provider_id.clone(),
            instance_id: right_id.instance_id.clone(),
            native_session_id: left_id.native_session_id.clone()
        })
        .is_err());
    let left_runtime = router.route(&left_id).unwrap();
    let right_runtime = router.route(&right_id).unwrap();
    let (left_result, right_result) = tokio::join!(
        prompt_with_explicit_permission(left_runtime, left_session.clone(), "left"),
        prompt_with_explicit_permission(right_runtime, right_session.clone(), "right")
    );
    assert_eq!(left_result["stopReason"], "end_turn");
    assert_eq!(right_result["stopReason"], "end_turn");
    left.shutdown().await.unwrap();
    right.shutdown().await.unwrap();
}
