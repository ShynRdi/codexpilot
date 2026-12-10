#![cfg(unix)]

use anyhow::{bail, Context, Result};
use reqwest::header::{CONTENT_TYPE, COOKIE, ORIGIN, SET_COOKIE};
use serde_json::json;
use std::{
    fs,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    process::{Child, Command as TokioCommand},
    time::sleep,
};

fn disposable_directory() -> Result<PathBuf> {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let path =
        PathBuf::from("/tmp").join(format!("codexpilot-https-{}-{nonce}", std::process::id()));
    fs::create_dir(&path)?;
    Ok(path)
}

fn run(program: &str, args: &[&str]) -> Result<()> {
    let output = Command::new(program).args(args).output()?;
    if !output.status.success() {
        bail!(
            "{program} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

fn make_certificates(directory: &Path) -> Result<(PathBuf, PathBuf, PathBuf)> {
    let ca_key = directory.join("ca.key");
    let ca_cert = directory.join("ca.pem");
    let server_key = directory.join("server.key");
    let server_csr = directory.join("server.csr");
    let server_cert = directory.join("server.pem");
    let san = directory.join("san.cnf");
    fs::write(&san, "[v3_req]\nsubjectAltName = IP:127.0.0.1\n")?;
    run(
        "openssl",
        &[
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-days",
            "1",
            "-keyout",
            ca_key.to_str().context("CA key path")?,
            "-out",
            ca_cert.to_str().context("CA cert path")?,
            "-subj",
            "/CN=CodexPilot disposable CA",
        ],
    )?;
    run(
        "openssl",
        &[
            "req",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            server_key.to_str().context("server key path")?,
            "-out",
            server_csr.to_str().context("server CSR path")?,
            "-subj",
            "/CN=127.0.0.1",
        ],
    )?;
    run(
        "openssl",
        &[
            "x509",
            "-req",
            "-days",
            "1",
            "-in",
            server_csr.to_str().context("server CSR path")?,
            "-CA",
            ca_cert.to_str().context("CA cert path")?,
            "-CAkey",
            ca_key.to_str().context("CA key path")?,
            "-CAcreateserial",
            "-out",
            server_cert.to_str().context("server cert path")?,
            "-extfile",
            san.to_str().context("SAN path")?,
            "-extensions",
            "v3_req",
        ],
    )?;
    Ok((ca_cert, server_cert, server_key))
}

async fn pairing_code(config: &Path) -> Result<String> {
    let socket = config.with_file_name("codexpilot-management.sock");
    let mut stream = UnixStream::connect(socket).await?;
    stream.write_all(b"{\"method\":\"pairing.get\"}\n").await?;
    let mut response = String::new();
    stream.read_to_string(&mut response).await?;
    serde_json::from_str::<serde_json::Value>(&response)?["code"]
        .as_str()
        .map(str::to_owned)
        .context("pairing code missing")
}

async fn wait_for_health(client: &reqwest::Client, url: &str) -> Result<()> {
    for _ in 0..120 {
        if client
            .get(url)
            .send()
            .await
            .is_ok_and(|response| response.status().is_success())
        {
            return Ok(());
        }
        sleep(Duration::from_millis(50)).await;
    }
    bail!("server did not become healthy: {url}");
}

async fn stop(child: &mut Child) -> Result<()> {
    if child.id().is_some() {
        child.kill().await?;
        let _ = child.wait().await?;
    }
    Ok(())
}

async fn spawn_server(
    bind: &str,
    config: &Path,
    socket: &Path,
    web_dir: &Path,
    cert: Option<(&Path, &Path)>,
) -> Result<Child> {
    let mut command = TokioCommand::new(env!("CARGO_BIN_EXE_codexpilot"));
    command.args([
        "--socket",
        socket.to_str().context("native socket path")?,
        "serve",
        "--bind",
        bind,
        "--web-dir",
        web_dir.to_str().context("web directory path")?,
        "--config",
        config.to_str().context("config path")?,
    ]);
    if let Some((cert, key)) = cert {
        command.args([
            "--tls-cert",
            cert.to_str().context("certificate path")?,
            "--tls-key",
            key.to_str().context("key path")?,
        ]);
    }
    Ok(command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?)
}

#[tokio::test]
async fn native_https_startup_and_boundaries_are_executable() -> Result<()> {
    rustls::crypto::ring::default_provider()
        .install_default()
        .map_err(|_| anyhow::anyhow!("test Rustls CryptoProvider was already installed"))?;
    let directory = disposable_directory()?;
    let result = async {
        let (ca, cert, key) = make_certificates(&directory)?;
        let web_dir = directory.join("web");
        fs::create_dir(&web_dir)?;
        fs::write(
            web_dir.join("index.html"),
            "<!doctype html><title>HTTPS fixture</title>",
        )?;
        let mock_socket = directory.join("mock.sock");
        let mut mock = TokioCommand::new(env!("CARGO_BIN_EXE_compatibility_mock_daemon"))
            .arg(&mock_socket)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        for _ in 0..100 {
            if mock_socket.exists() {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
        if !mock_socket.exists() {
            bail!("mock daemon did not create its socket");
        }
        let config = directory.join("https-config.json");
        let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let base = format!("https://127.0.0.1:{port}");
        let ca_client = reqwest::Client::builder()
            .add_root_certificate(reqwest::Certificate::from_pem(&fs::read(&ca)?)?)
            .build()?;
        let mut https = spawn_server(
            &format!("127.0.0.1:{port}"),
            &config,
            &mock_socket,
            &web_dir,
            Some((&cert, &key)),
        )
        .await?;
        wait_for_health(&ca_client, &format!("{base}/healthz")).await?;

        let untrusted = reqwest::Client::new();
        if untrusted
            .get(format!("{base}/healthz"))
            .send()
            .await
            .is_ok()
        {
            bail!("untrusted certificate was accepted");
        }
        let code = pairing_code(&config).await?;
        let paired = ca_client
            .post(format!("{base}/api/auth/pair"))
            .header(ORIGIN, &base)
            .header(CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(
                &json!({"code":code,"deviceName":"native-https-fixture"}),
            )?)
            .send()
            .await?;
        if !paired.status().is_success() {
            bail!("HTTPS pairing failed: {}", paired.status());
        }
        let set_cookie = paired
            .headers()
            .get(SET_COOKIE)
            .and_then(|value| value.to_str().ok())
            .context("secure cookie missing")?;
        if !set_cookie.contains("Secure") {
            bail!("HTTPS auth cookie was not marked Secure");
        }
        let cookie = set_cookie
            .split(';')
            .next()
            .context("cookie value missing")?;
        let sessions = ca_client
            .get(format!("{base}/api/sessions"))
            .header(COOKIE, cookie)
            .send()
            .await?;
        if sessions.status() != reqwest::StatusCode::OK {
            bail!("authenticated HTTPS request failed: {}", sessions.status());
        }
        let push = ca_client
            .get(format!("{base}/api/auth/push/status"))
            .header(COOKIE, cookie)
            .send()
            .await?;
        if push.status() != reqwest::StatusCode::OK {
            bail!("authenticated Web Push status failed: {}", push.status());
        }
        let ws_status = Command::new("curl")
            .args([
                "--silent",
                "--show-error",
                "--output",
                "/dev/null",
                "--write-out",
                "%{http_code}",
                "--cacert",
                ca.to_str().context("CA path")?,
                "--max-time",
                "3",
                "--http1.1",
                "--cookie",
                cookie,
                "-H",
                &format!("Origin: {base}"),
                "-H",
                "Connection: Upgrade",
                "-H",
                "Upgrade: websocket",
                "-H",
                "Sec-WebSocket-Version: 13",
                "-H",
                "Sec-WebSocket-Key: Y29kZXhzcGlsb3Q=",
                &format!("{base}/api/events/thread-test"),
            ])
            .output()?;
        if String::from_utf8_lossy(&ws_status.stdout).trim() != "101" {
            bail!(
                "authenticated WSS did not upgrade: {}",
                String::from_utf8_lossy(&ws_status.stdout)
            );
        }
        stop(&mut https).await?;

        let http_config = directory.join("http-config.json");
        let http_port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let http_client = reqwest::Client::new();
        let mut http = spawn_server(
            &format!("127.0.0.1:{http_port}"),
            &http_config,
            &mock_socket,
            &web_dir,
            None,
        )
        .await?;
        wait_for_health(
            &http_client,
            &format!("http://127.0.0.1:{http_port}/healthz"),
        )
        .await?;
        stop(&mut http).await?;
        stop(&mut mock).await?;
        Ok::<(), anyhow::Error>(())
    }
    .await;
    let _ = fs::remove_dir_all(&directory);
    result
}
