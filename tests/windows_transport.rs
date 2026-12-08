#![cfg(windows)]

use codexpilot::transport::connect_windows;
use std::{io, path::PathBuf, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::ServerOptions,
    time::timeout,
};

fn pipe_name(label: &str) -> PathBuf {
    PathBuf::from(format!(
        r"\\.\pipe\codexpilot-{label}-{}",
        std::process::id()
    ))
}

#[tokio::test]
async fn named_pipe_success_disconnect_and_concurrent_clients() -> anyhow::Result<()> {
    let name = pipe_name("success");
    let mut server = ServerOptions::new().max_instances(8).create(&name)?;
    let accept = tokio::spawn({
        let name = name.clone();
        async move {
            for _ in 0..2 {
                server.connect().await?;
                let connected = server;
                server = ServerOptions::new().max_instances(8).create(&name)?;
                tokio::spawn(async move {
                    let mut connected = connected;
                    let _ = connected.write_all(b"fixture").await;
                });
            }
            Ok::<_, io::Error>(())
        }
    });
    let first = connect_windows(&name, false).await?;
    let second = connect_windows(&name, false).await?;
    let mut first = first;
    let mut bytes = [0_u8; 7];
    first.read_exact(&mut bytes).await?;
    assert_eq!(&bytes, b"fixture");
    drop(second);
    accept.await.expect("fixture task panicked")?;
    Ok(())
}

#[tokio::test]
async fn missing_pipe_returns_immediately_without_explicit_wait() {
    let name = pipe_name("missing");
    let result = connect_windows(&name, false).await;
    assert!(result.is_err());
    let error = result.unwrap_err();
    assert_eq!(
        error
            .root_cause()
            .downcast_ref::<io::Error>()
            .and_then(io::Error::raw_os_error),
        Some(2)
    );
}

#[tokio::test]
async fn busy_pipe_and_wait_timeout_do_not_block_tokio() -> anyhow::Result<()> {
    let name = pipe_name("busy");
    let server = ServerOptions::new().max_instances(1).create(&name)?;
    let accept = tokio::spawn(async move { server.connect().await });
    let client = connect_windows(&name, false).await?;
    let accepted = accept.await.expect("fixture task panicked")?;
    let busy = timeout(Duration::from_millis(250), connect_windows(&name, false)).await;
    assert!(
        busy.is_err(),
        "busy pipe should remain bounded by the test timeout"
    );
    drop(accepted);
    drop(client);

    let missing = pipe_name("wait-timeout");
    let bounded = timeout(Duration::from_millis(250), connect_windows(&missing, true)).await;
    assert!(
        bounded.is_err(),
        "configured missing endpoint should yield to Tokio"
    );
    Ok(())
}
