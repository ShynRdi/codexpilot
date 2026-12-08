use anyhow::Result;
use std::path::Path;
use tokio::time::{timeout, Duration};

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
        let path = path
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("native endpoint is not UTF-8"))?;
        Ok(timeout(
            Duration::from_secs(30),
            tokio::net::windows::named_pipe::ClientOptions::new().open(path),
        )
        .await??)
    }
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
