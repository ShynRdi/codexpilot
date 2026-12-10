#![cfg(unix)]

use anyhow::{bail, Context, Result};
use futures_util::StreamExt;
use reqwest::header::{HeaderValue, CONTENT_TYPE, COOKIE, ORIGIN, SET_COOKIE};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    time::{sleep, timeout},
};
use tokio_tungstenite::{connect_async, tungstenite::client::IntoClientRequest};

fn temporary_directory() -> Result<PathBuf> {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    // macOS limits Unix-domain socket paths to SUN_LEN. Keep this disposable
    // fixture root short because the management socket is created beneath it.
    let path = PathBuf::from("/tmp").join(format!("cp-{}-{nonce}", std::process::id()));
    fs::create_dir(&path)?;
    Ok(path)
}

async fn local_pairing_code(config: &Path) -> Result<String> {
    let socket_path = config.with_file_name("codexpilot-management.sock");
    let mut stream = UnixStream::connect(&socket_path).await?;
    stream
        .write_all(
            br#"{"method":"pairing.get"}
"#,
        )
        .await?;
    let mut response = String::new();
    stream.read_to_string(&mut response).await?;
    let value: Value = serde_json::from_str(&response)?;
    value["code"]
        .as_str()
        .map(str::to_owned)
        .context("local management did not return a pairing code")
}

async fn wait_for_health(client: &reqwest::Client, base: &str) -> Result<()> {
    for _ in 0..600 {
        if client
            .get(format!("{base}/healthz"))
            .send()
            .await
            .is_ok_and(|response| response.status().is_success())
        {
            return Ok(());
        }
        sleep(Duration::from_millis(50)).await;
    }
    bail!("packaged server did not become healthy")
}

fn fixture_config(path: &Path, executable: &Path, workspace: &Path) -> Result<()> {
    let config = json!({
        "schemaVersion": 1,
        "providers": [{
            "providerId": "custom-acp",
            "instanceId": "fixture-acp",
            "displayName": "Deterministic ACP fixture",
            "executable": executable,
            "args": [],
            "enabled": true,
            "protocol": "acp",
            "workspaceRoots": [workspace]
        }]
    });
    fs::write(
        path.with_file_name("agents.json"),
        serde_json::to_vec_pretty(&config)?,
    )?;
    Ok(())
}

fn spawn_server(config: &Path, bind: &str, web_dir: &Path) -> Result<Child> {
    let native_socket = config.with_file_name("no-codex.sock");
    Ok(Command::new(env!("CARGO_BIN_EXE_codexpilot"))
        .args([
            "--socket",
            native_socket.to_str().context("native socket path")?,
            "serve",
            "--bind",
            bind,
            "--web-dir",
            web_dir.to_str().context("web directory path")?,
            "--config",
            config.to_str().context("config path")?,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?)
}

fn cookie_from(response: &reqwest::Response) -> Result<String> {
    response
        .headers()
        .get(SET_COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(str::to_owned)
        .context("pairing response did not set a device cookie")
}

fn event_kind(value: &Value) -> Option<&str> {
    value.get("kind").and_then(Value::as_str)
}

#[tokio::test]
async fn packaged_server_runs_universal_acp_session_without_codex() -> Result<()> {
    let directory = temporary_directory()?;
    let config = directory.join("config.json");
    let workspace = directory.join("workspace");
    let web_dir = directory.join("web");
    fs::create_dir(&workspace)?;
    fs::create_dir(&web_dir)?;
    fs::write(
        web_dir.join("index.html"),
        "<!doctype html><title>fixture</title>",
    )?;
    let fixture = PathBuf::from(env!("CARGO_BIN_EXE_acp_fixture_agent"));
    fixture_config(&config, &fixture, &workspace)?;

    let port = std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port();
    let base = format!("http://127.0.0.1:{port}");
    let client = reqwest::Client::new();
    let mut server = spawn_server(&config, &format!("127.0.0.1:{port}"), &web_dir)?;
    let result = async {
        wait_for_health(&client, &base).await?;
        let code = local_pairing_code(&config).await?;
        let paired = client
            .post(format!("{base}/api/auth/pair"))
            .header(ORIGIN, &base)
            .header(CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(
                &json!({"code": code, "deviceName": "universal-http-fixture"}),
            )?)
            .send()
            .await?;
        if !paired.status().is_success() {
            bail!("pairing failed with {}", paired.status());
        }
        let cookie = cookie_from(&paired)?;
        let agents = client
            .get(format!("{base}/api/v2/agents"))
            .header(COOKIE, &cookie)
            .send()
            .await?;
        let agents: Value = serde_json::from_slice(&agents.bytes().await?)?;
        assert_eq!(
            agents["runtime"]["providers"][0]["instance"]["instanceId"],
            "fixture-acp"
        );

        let native_sessions = client
            .get(format!("{base}/api/sessions"))
            .header(COOKIE, &cookie)
            .send()
            .await?;
        assert_eq!(
            native_sessions.status(),
            reqwest::StatusCode::SERVICE_UNAVAILABLE
        );
        let native_error: Value = serde_json::from_slice(&native_sessions.bytes().await?)?;
        assert_eq!(native_error["error"]["code"], "AGENT_UNAVAILABLE");

        let created = client
            .post(format!("{base}/api/v2/sessions"))
            .header(COOKIE, &cookie)
            .header(ORIGIN, &base)
            .header(CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(&json!({
                "instanceId": "fixture-acp",
                "workspace": workspace,
                "clientRequestId": "create-http-fixture"
            }))?)
            .send()
            .await?;
        assert_eq!(created.status(), reqwest::StatusCode::CREATED);
        let session: Value = serde_json::from_slice(&created.bytes().await?)?;
        let session_id = session["id"].as_str().context("session id")?.to_owned();
        assert_eq!(session["providerId"], "custom-acp");
        assert_eq!(session["instanceId"], "fixture-acp");
        assert_eq!(session["displayName"], "Deterministic ACP fixture");
        assert_eq!(session["protocol"], "agent-client-protocol-stdio");
        assert_eq!(
            session["nativeSessionId"].as_str().map(str::is_empty),
            Some(false)
        );

        let created_second = client
            .post(format!("{base}/api/v2/sessions"))
            .header(COOKIE, &cookie)
            .header(ORIGIN, &base)
            .header(CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(&json!({
                "instanceId": "fixture-acp",
                "workspace": workspace,
                "clientRequestId": "create-http-fixture-second"
            }))?)
            .send()
            .await?;
        assert_eq!(created_second.status(), reqwest::StatusCode::CREATED);
        let second_session: Value = serde_json::from_slice(&created_second.bytes().await?)?;
        assert_ne!(
            session_id,
            second_session["id"].as_str().unwrap_or_default()
        );
        assert_ne!(
            session["nativeSessionId"], second_session["nativeSessionId"],
            "independent fixture processes must not reuse native session IDs"
        );

        let listed = client
            .get(format!("{base}/api/v2/sessions?limit=100"))
            .header(COOKIE, &cookie)
            .send()
            .await?;
        assert_eq!(listed.status(), reqwest::StatusCode::OK);
        let listed: Value = serde_json::from_slice(&listed.bytes().await?)?;
        let items = listed["items"]
            .as_array()
            .context("universal session list")?;
        assert!(items.iter().any(|item| item["id"] == session_id));
        assert!(items.iter().all(|item| {
            item["providerId"] == "custom-acp"
                && item["instanceId"] == "fixture-acp"
                && item["displayName"] == "Deterministic ACP fixture"
                && item["protocol"] == "agent-client-protocol-stdio"
        }));

        let ws_url = format!("ws://127.0.0.1:{port}/api/v2/sessions/{session_id}/events");
        let mut request = ws_url.into_client_request()?;
        request
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie)?);
        request
            .headers_mut()
            .insert(ORIGIN, HeaderValue::from_str(&base)?);
        let (mut socket, _) = connect_async(request).await?;

        let turn = client
            .post(format!("{base}/api/v2/sessions/{session_id}/turns"))
            .header(COOKIE, &cookie)
            .header(ORIGIN, &base)
            .header(CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(&json!({
                "clientRequestId": "turn-http-fixture",
                "text": "deterministic prompt",
                "attachments": []
            }))?)
            .send()
            .await?;
        assert_eq!(turn.status(), reqwest::StatusCode::ACCEPTED);

        let permission = timeout(Duration::from_secs(5), async {
            loop {
                let message = socket.next().await.context("WebSocket closed")??;
                if let Ok(text) = message.to_text() {
                    let value: Value = serde_json::from_str(text)?;
                    if event_kind(&value) == Some("permission.requested") {
                        break Ok::<Value, anyhow::Error>(value);
                    }
                }
            }
        })
        .await??;
        let _ = permission;

        let permissions = client
            .get(format!("{base}/api/v2/sessions/{session_id}/permissions"))
            .header(COOKIE, &cookie)
            .send()
            .await?;
        let permissions: Value = serde_json::from_slice(&permissions.bytes().await?)?;
        let permission_id = permissions["items"][0]["id"]
            .as_str()
            .context("permission id")?
            .to_owned();
        let decision = client
            .post(format!(
                "{base}/api/v2/sessions/{session_id}/permissions/{permission_id}"
            ))
            .header(COOKIE, &cookie)
            .header(ORIGIN, &base)
            .header(CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(&json!({"optionId": "reject"}))?)
            .send()
            .await?;
        assert_eq!(decision.status(), reqwest::StatusCode::OK);

        let mut saw_delta = false;
        let mut saw_completion = false;
        for _ in 0..8 {
            let message = match timeout(Duration::from_secs(5), socket.next()).await? {
                Some(message) => message?,
                None => break,
            };
            if let Ok(text) = message.to_text() {
                let value: Value = serde_json::from_str(text)?;
                saw_delta |= event_kind(&value) == Some("message.delta");
                saw_completion |= event_kind(&value) == Some("turn.completed");
                if saw_delta && saw_completion {
                    break;
                }
            }
        }
        assert!(saw_delta, "normalized ACP message.delta was not streamed");
        assert!(saw_completion, "normalized turn.completed was not streamed");

        let snapshot = client
            .get(format!("{base}/api/v2/sessions/{session_id}/snapshot"))
            .header(COOKIE, &cookie)
            .send()
            .await?;
        let snapshot: Value = serde_json::from_slice(&snapshot.bytes().await?)?;
        assert!(snapshot["messages"]
            .as_array()
            .is_some_and(|messages| messages.len() <= 100));
        assert!(snapshot.get("hasOlder").is_some());
        assert!(snapshot.get("olderCursor").is_some());
        assert!(snapshot["messages"].as_array().is_some_and(|messages| {
            messages
                .iter()
                .any(|message| message["content"].to_string().contains("fixture-stream"))
        }));
        Ok::<(), anyhow::Error>(())
    }
    .await;
    let _ = server.kill();
    let _ = server.wait();
    let _ = fs::remove_dir_all(&directory);
    result
}

#[tokio::test]
async fn multi_device_auth_and_installation_cookies_are_isolated() -> Result<()> {
    let directory = temporary_directory()?;
    let config_a = directory.join("config-a.json");
    let workspace_a = directory.join("workspace-a");
    let web_a = directory.join("web-a");
    fs::create_dir(&workspace_a)?;
    fs::create_dir(&web_a)?;
    fs::write(
        web_a.join("index.html"),
        "<!doctype html><title>fixture</title>",
    )?;
    let fixture = PathBuf::from(env!("CARGO_BIN_EXE_acp_fixture_agent"));
    fixture_config(&config_a, &fixture, &workspace_a)?;
    let port_a = std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port();
    let base_a = format!("http://127.0.0.1:{port_a}");
    let client_a = reqwest::Client::new();
    let mut server_a = spawn_server(&config_a, &format!("127.0.0.1:{port_a}"), &web_a)?;
    let result = async {
        wait_for_health(&client_a, &base_a).await?;
        let unauthenticated = client_a
            .get(format!("{base_a}/api/auth/state"))
            .send()
            .await?;
        let state: Value = serde_json::from_slice(&unauthenticated.bytes().await?)?;
        assert_eq!(state["paired"], false);
        assert_eq!(state["hostHasDevices"], false);

        let first_code = local_pairing_code(&config_a).await?;
        let first = client_a
            .post(format!("{base_a}/api/auth/pair"))
            .header(ORIGIN, &base_a)
            .header(CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(
                &json!({"code": first_code, "deviceName": "first"}),
            )?)
            .send()
            .await?;
        let first_cookie = cookie_from(&first)?;
        assert!(first.status().is_success());
        assert!(first_cookie.starts_with("cp_auth_"));

        let second_state = client_a
            .get(format!("{base_a}/api/auth/state"))
            .send()
            .await?;
        let second_state: Value = serde_json::from_slice(&second_state.bytes().await?)?;
        assert_eq!(second_state["paired"], false);
        assert_eq!(second_state["hostHasDevices"], true);

        let pairing = client_a
            .post(format!("{base_a}/api/auth/pairing"))
            .header(COOKIE, &first_cookie)
            .header(ORIGIN, &base_a)
            .header(CONTENT_TYPE, "application/json")
            .body("{}")
            .send()
            .await?;
        assert_eq!(pairing.status(), reqwest::StatusCode::OK);
        let pairing: Value = serde_json::from_slice(&pairing.bytes().await?)?;
        let second = client_a
            .post(format!("{base_a}/api/auth/pair"))
            .header(ORIGIN, &base_a)
            .header(CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(&json!({
                "code": pairing["pairingCode"],
                "deviceName": "second"
            }))?)
            .send()
            .await?;
        let second_cookie = cookie_from(&second)?;
        assert!(second.status().is_success());
        assert_eq!(
            first_cookie.split('=').next(),
            second_cookie.split('=').next()
        );
        assert_ne!(first_cookie, second_cookie);

        for cookie in [&first_cookie, &second_cookie] {
            let agents = client_a
                .get(format!("{base_a}/api/v2/agents"))
                .header(COOKIE, cookie.as_str())
                .send()
                .await?;
            assert_eq!(agents.status(), reqwest::StatusCode::OK);
        }

        let devices = client_a
            .get(format!("{base_a}/api/auth/devices"))
            .header(COOKIE, &first_cookie)
            .send()
            .await?;
        let devices: Value = serde_json::from_slice(&devices.bytes().await?)?;
        let second_id = devices["devices"]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["name"] == "second"))
            .and_then(|item| item["id"].as_str())
            .context("second device id")?;
        let revoked = client_a
            .delete(format!("{base_a}/api/auth/devices/{second_id}"))
            .header(COOKIE, &first_cookie)
            .header(ORIGIN, &base_a)
            .send()
            .await?;
        assert_eq!(revoked.status(), reqwest::StatusCode::OK);
        let second_after_revoke = client_a
            .get(format!("{base_a}/api/v2/agents"))
            .header(COOKIE, &second_cookie)
            .send()
            .await?;
        assert_eq!(
            second_after_revoke.status(),
            reqwest::StatusCode::UNAUTHORIZED
        );
        let first_after_revoke = client_a
            .get(format!("{base_a}/api/v2/agents"))
            .header(COOKIE, &first_cookie)
            .send()
            .await?;
        assert_eq!(first_after_revoke.status(), reqwest::StatusCode::OK);

        let directory_b = directory.join("installation-b");
        fs::create_dir(&directory_b)?;
        let config_b = directory_b.join("config.json");
        let workspace_b = directory_b.join("workspace");
        let web_b = directory_b.join("web");
        fs::create_dir(&workspace_b)?;
        fs::create_dir(&web_b)?;
        fs::write(
            web_b.join("index.html"),
            "<!doctype html><title>fixture</title>",
        )?;
        fixture_config(&config_b, &fixture, &workspace_b)?;
        let port_b = std::net::TcpListener::bind("127.0.0.1:0")?
            .local_addr()?
            .port();
        let base_b = format!("http://127.0.0.1:{port_b}");
        let mut server_b = spawn_server(&config_b, &format!("127.0.0.1:{port_b}"), &web_b)?;
        wait_for_health(&client_a, &base_b).await?;
        let code_b = local_pairing_code(&config_b).await?;
        let paired_b = client_a
            .post(format!("{base_b}/api/auth/pair"))
            .header(ORIGIN, &base_b)
            .header(CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(
                &json!({"code": code_b, "deviceName": "installation-b"}),
            )?)
            .send()
            .await?;
        let cookie_b = cookie_from(&paired_b)?;
        assert!(paired_b.status().is_success());
        assert_ne!(first_cookie.split('=').next(), cookie_b.split('=').next());
        let cross_installation = client_a
            .get(format!("{base_b}/api/v2/agents"))
            .header(COOKIE, &first_cookie)
            .send()
            .await?;
        assert_eq!(
            cross_installation.status(),
            reqwest::StatusCode::UNAUTHORIZED
        );
        let _ = server_b.kill();
        let _ = server_b.wait();
        Ok::<(), anyhow::Error>(())
    }
    .await;
    let _ = server_a.kill();
    let _ = server_a.wait();
    let _ = fs::remove_dir_all(&directory);
    result
}
