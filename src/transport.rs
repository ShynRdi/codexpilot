#[cfg(windows)]
use anyhow::bail;
use anyhow::Result;
use std::path::Path;
#[cfg(unix)]
use tokio::time::timeout;
use tokio::time::Duration;
#[cfg(windows)]
use tokio::time::{sleep, Instant};

#[cfg(unix)]
pub type NativeStream = tokio::net::UnixStream;

#[cfg(windows)]
pub type NativeStream = tokio::net::windows::named_pipe::NamedPipeClient;

pub async fn connect(path: &Path) -> Result<NativeStream> {
    #[cfg(unix)]
    {
        Ok(timeout(
            Duration::from_secs(30),
            tokio::net::UnixStream::connect(path),
        )
        .await??)
    }
    #[cfg(windows)]
    {
        // The default Codex endpoint is a best-effort local convention. Only
        // an explicitly configured endpoint may wait for a server to create
        // its pipe; a guessed endpoint returns ERROR_FILE_NOT_FOUND directly.
        connect_windows(
            path,
            std::env::var_os("CODEXPILOT_NATIVE_ENDPOINT").is_some(),
        )
        .await
    }
}

#[cfg(windows)]
pub async fn connect_windows(
    path: &Path,
    wait_for_configured_endpoint: bool,
) -> Result<NativeStream> {
    let path = path
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("native endpoint is not UTF-8"))?;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match tokio::net::windows::named_pipe::ClientOptions::new().open(path) {
            Ok(client) => return Ok(client),
            Err(error) if retryable_pipe_error(&error, wait_for_configured_endpoint) => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    bail!("timed out waiting 30 seconds for configured named pipe endpoint")
                }
                sleep(remaining.min(Duration::from_millis(50))).await;
            }
            Err(error) => return Err(error.into()),
        }
    }
}

#[cfg(windows)]
fn retryable_pipe_error(error: &std::io::Error, wait_for_configured_endpoint: bool) -> bool {
    matches!(error.raw_os_error(), Some(231))
        || (wait_for_configured_endpoint && error.raw_os_error() == Some(2))
}

pub const fn kind() -> &'static str {
    #[cfg(unix)]
    {
        "unix-socket"
    }
    #[cfg(windows)]
    {
        "windows-named-pipe"
    }
}
