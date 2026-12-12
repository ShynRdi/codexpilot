use crate::{acp, agent::SessionIdentity};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader, BufWriter},
    process::{Child, ChildStdin, Command},
    sync::{broadcast, oneshot, Mutex},
    time::timeout,
};

const INITIALIZE_DEADLINE: Duration = Duration::from_secs(30);
const SESSION_DEADLINE: Duration = Duration::from_secs(60);
const CANCELLATION_DEADLINE: Duration = Duration::from_secs(30);
const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);
const WRITE_DEADLINE: Duration = Duration::from_secs(10);
const MAX_PROMPT_BYTES: usize = 65_536;

#[derive(Clone, Debug)]
pub struct ManagedAcpConfig {
    pub provider_id: String,
    pub instance_id: String,
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
}

impl ManagedAcpConfig {
    pub fn validate(&self) -> Result<()> {
        if self.provider_id.trim().is_empty() || self.instance_id.trim().is_empty() {
            bail!("ACP provider and instance identities are required");
        }
        if !self.executable.is_absolute() {
            bail!("ACP executable must be an absolute path");
        }
        if !self.cwd.is_absolute() {
            bail!("ACP working directory must be an absolute path");
        }
        if !self.cwd.is_dir() {
            bail!("ACP working directory does not exist");
        }
        Ok(())
    }
}

struct RuntimeInner {
    provider_id: String,
    instance_id: String,
    writer: Mutex<BufWriter<ChildStdin>>,
    child: Mutex<Child>,
    pending: Mutex<HashMap<String, oneshot::Sender<Result<Value>>>>,
    next_id: AtomicU64,
    connected: AtomicBool,
    events: broadcast::Sender<Value>,
    model: Mutex<Option<String>>,
}

#[derive(Clone)]
pub struct ManagedAcpRuntime {
    inner: Arc<RuntimeInner>,
}

impl ManagedAcpRuntime {
    pub async fn spawn(config: ManagedAcpConfig) -> Result<Self> {
        config.validate()?;
        let mut command = Command::new(&config.executable);
        command
            .args(&config.args)
            .current_dir(&config.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let mut child = command
            .spawn()
            .with_context(|| format!("spawn ACP agent provider {}", config.provider_id))?;
        let stdin = child.stdin.take().context("ACP agent stdin unavailable")?;
        let stdout = child
            .stdout
            .take()
            .context("ACP agent stdout unavailable")?;
        let (events, _) = broadcast::channel(512);
        let inner = Arc::new(RuntimeInner {
            provider_id: config.provider_id,
            instance_id: config.instance_id,
            writer: Mutex::new(BufWriter::new(stdin)),
            child: Mutex::new(child),
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            connected: AtomicBool::new(true),
            events,
            model: Mutex::new(None),
        });
        spawn_reader(Arc::clone(&inner), stdout);
        Ok(Self { inner })
    }

    pub fn events(&self) -> broadcast::Receiver<Value> {
        self.inner.events.subscribe()
    }

    pub fn is_connected(&self) -> bool {
        self.inner.connected.load(Ordering::Acquire)
    }

    pub fn identity(&self, native_session_id: &str) -> Result<SessionIdentity> {
        validate_identity(native_session_id, "native session")?;
        Ok(SessionIdentity {
            provider_id: self.inner.provider_id.clone(),
            instance_id: self.inner.instance_id.clone(),
            native_session_id: native_session_id.to_owned(),
        })
    }

    pub async fn initialize(&self) -> Result<Value> {
        let response = self.request_with_deadline(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientInfo": {"name": "codexpilot", "title": "CodexPilot", "version": env!("CARGO_PKG_VERSION")},
                "clientCapabilities": {
                    "fs": {"readTextFile": false, "writeTextFile": false},
                    "terminal": false,
                    "elicitation": false
                }
            }),
            INITIALIZE_DEADLINE,
        )
        .await;
        let response = response?;
        let version = response
            .get("protocolVersion")
            .and_then(Value::as_u64)
            .context("ACP initialize response missing numeric protocolVersion")?;
        if version != 1 {
            bail!("unsupported ACP protocol version {version}; expected 1");
        }
        if !response
            .get("agentCapabilities")
            .is_some_and(Value::is_object)
        {
            bail!("ACP initialize response missing agentCapabilities");
        }
        Ok(response)
    }

    pub async fn new_session(&self, cwd: &Path) -> Result<String> {
        let cwd = absolute_utf8_path(cwd, "session cwd")?;
        let result = self
            .request_with_deadline(
                "session/new",
                json!({"cwd": cwd, "mcpServers": []}),
                SESSION_DEADLINE,
            )
            .await?;
        let id = result
            .get("sessionId")
            .and_then(Value::as_str)
            .context("ACP session/new response missing sessionId")?;
        validate_identity(id, "session")?;
        self.record_model(&result).await;
        Ok(id.to_owned())
    }

    pub async fn load_session(&self, session_id: &str, cwd: &Path) -> Result<Value> {
        validate_identity(session_id, "session")?;
        let cwd = absolute_utf8_path(cwd, "session cwd")?;
        let result = self
            .request_with_deadline(
                "session/load",
                json!({"sessionId": session_id, "cwd": cwd, "mcpServers": []}),
                SESSION_DEADLINE,
            )
            .await?;
        self.record_model(&result).await;
        Ok(result)
    }

    async fn record_model(&self, result: &Value) {
        *self.inner.model.lock().await = result["models"]["currentModelId"]
            .as_str()
            .map(str::to_owned);
    }

    pub async fn current_model(&self) -> Option<String> {
        self.inner.model.lock().await.clone()
    }

    pub async fn prompt(&self, session_id: &str, text: &str) -> Result<Value> {
        validate_identity(session_id, "session")?;
        if text.trim().is_empty() || text.len() > MAX_PROMPT_BYTES {
            bail!("ACP prompt must contain 1–65536 bytes");
        }
        self.request_with_deadline(
            "session/prompt",
            json!({"sessionId": session_id, "prompt": [{"type": "text", "text": text}]}),
            prompt_deadline(),
        )
        .await
    }

    pub async fn cancel(&self, session_id: &str) -> Result<()> {
        validate_identity(session_id, "session")?;
        self.notify(
            "session/cancel",
            json!({"sessionId": session_id}),
            CANCELLATION_DEADLINE,
        )
        .await
    }

    /// Answer one exact ACP agent request. Callers must obtain the request ID
    /// from the event stream and decide explicitly; no permission is granted
    /// automatically.
    pub async fn respond(&self, request_id: Value, result: Value) -> Result<()> {
        if !request_id.is_string() && !request_id.is_u64() && !request_id.is_i64() {
            bail!("ACP request id must be a string or integer");
        }
        self.write_message(
            json!({"jsonrpc":"2.0", "id": request_id, "result": result}),
            CANCELLATION_DEADLINE,
        )
        .await
    }

    pub async fn shutdown(&self) -> Result<()> {
        if !self.inner.connected.swap(false, Ordering::AcqRel) {
            return Ok(());
        }
        let mut child = self.inner.child.lock().await;
        child.kill().await.context("stop ACP agent process")?;
        let _ = timeout(SHUTDOWN_GRACE, child.wait()).await;
        self.fail_pending("ACP agent stopped").await;
        Ok(())
    }

    async fn request_with_deadline(
        &self,
        method: &str,
        params: Value,
        deadline: Duration,
    ) -> Result<Value> {
        if !self.is_connected() {
            bail!("ACP agent connection is unavailable; refusing request");
        }
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let request_id = json!(id);
        let key = serde_json::to_string(&request_id).context("encode ACP request id")?;
        let (reply, response) = oneshot::channel();
        self.inner.pending.lock().await.insert(key.clone(), reply);
        if let Err(error) = self
            .write_message(
                json!({"jsonrpc":"2.0", "id": request_id, "method": method, "params": params}),
                WRITE_DEADLINE,
            )
            .await
        {
            self.inner.pending.lock().await.remove(&key);
            return Err(error);
        }
        match timeout(deadline, response).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => bail!("ACP response channel closed"),
            Err(_) => {
                self.inner.pending.lock().await.remove(&key);
                bail!("ACP request timed out; outcome is unknown and must not be retried")
            }
        }
    }

    async fn notify(&self, method: &str, params: Value, deadline: Duration) -> Result<()> {
        if !self.is_connected() {
            bail!("ACP agent connection is unavailable; refusing notification");
        }
        self.write_message(
            json!({"jsonrpc":"2.0", "method": method, "params": params}),
            deadline,
        )
        .await
    }

    async fn write_message(&self, value: Value, deadline: Duration) -> Result<()> {
        let line = acp::encode(&value)?;
        let mut writer = self.inner.writer.lock().await;
        timeout(deadline, writer.write_all(line.as_bytes()))
            .await
            .context("ACP message write timed out")?
            .context("write ACP message")?;
        timeout(deadline, writer.write_all(b"\n"))
            .await
            .context("ACP delimiter write timed out")?
            .context("write ACP delimiter")?;
        timeout(deadline, writer.flush())
            .await
            .context("ACP message flush timed out")?
            .context("flush ACP message")?;
        Ok(())
    }

    async fn fail_pending(&self, reason: &str) {
        let mut pending = self.inner.pending.lock().await;
        for (_, reply) in pending.drain() {
            let _ = reply.send(Err(anyhow::anyhow!(reason.to_owned())));
        }
    }
}

fn spawn_reader<R>(inner: Arc<RuntimeInner>, stdout: R)
where
    R: AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut reader = BufReader::new(stdout);
        loop {
            match read_bounded_line(&mut reader).await {
                Ok(Some(raw)) => match acp::parse_frame(&raw) {
                    Ok(message) => dispatch_message(&inner, message).await,
                    Err(error) => {
                        let _ = inner.events.send(json!({"method":"acp/protocol-error","params":{"message":error.to_string()}}));
                        break;
                    }
                },
                Ok(None) => break,
                Err(error) => {
                    let _ = inner.events.send(json!({"method":"acp/protocol-error","params":{"message":error.to_string()}}));
                    break;
                }
            }
        }
        inner.connected.store(false, Ordering::Release);
        let mut pending = inner.pending.lock().await;
        for (_, reply) in pending.drain() {
            let _ = reply.send(Err(anyhow::anyhow!(
                "ACP agent disconnected; request outcome is unknown"
            )));
        }
        let _ = inner.events.send(json!({"method":"acp/disconnected","params":{"providerId":inner.provider_id,"instanceId":inner.instance_id}}));
    });
}

async fn dispatch_message(inner: &Arc<RuntimeInner>, message: Value) {
    if let Some(id) = message.get("id") {
        if message.get("method").is_some() {
            let _ = inner.events.send(json!({
                "method": "acp/request",
                "params": {"requestId": id, "nativeMethod": message["method"], "params": message.get("params")}
            }));
            return;
        }
        let key = match serde_json::to_string(id) {
            Ok(value) => value,
            Err(_) => return,
        };
        if let Some(reply) = inner.pending.lock().await.remove(&key) {
            let result = if let Some(error) = message.get("error") {
                Err(anyhow::anyhow!("ACP request rejected: {error}"))
            } else {
                message
                    .get("result")
                    .cloned()
                    .context("ACP response missing result")
            };
            let _ = reply.send(result);
        } else {
            let _ = inner
                .events
                .send(json!({"method":"acp/unmatched-response","params":{"id":id}}));
        }
    } else if message.get("method").is_some() {
        let _ = inner.events.send(message);
    }
}

async fn read_bounded_line<R>(reader: &mut R) -> std::io::Result<Option<String>>
where
    R: AsyncBufRead + Unpin,
{
    let mut bytes = Vec::new();
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            if bytes.is_empty() {
                return Ok(None);
            }
            break;
        }
        if let Some(position) = available.iter().position(|byte| *byte == b'\n') {
            if bytes.len() + position > acp::MAX_FRAME_BYTES {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "ACP frame exceeds safety limit",
                ));
            }
            bytes.extend_from_slice(&available[..position]);
            reader.consume(position + 1);
            break;
        }
        if bytes.len() + available.len() > acp::MAX_FRAME_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "ACP frame exceeds safety limit",
            ));
        }
        bytes.extend_from_slice(available);
        let consumed = available.len();
        reader.consume(consumed);
    }
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "ACP frame is not UTF-8"))
}

fn absolute_utf8_path(path: &Path, label: &str) -> Result<String> {
    if !path.is_absolute() {
        bail!("{label} must be absolute");
    }
    path.to_str()
        .map(str::to_owned)
        .with_context(|| format!("{label} must be valid UTF-8"))
}

fn validate_identity(value: &str, label: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 256
        || value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        bail!("{label} identity is invalid");
    }
    Ok(())
}

fn prompt_deadline() -> Duration {
    std::env::var("CODEXPILOT_PROMPT_TIMEOUT_SECS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
        .map_or(Duration::from_secs(60 * 60), Duration::from_secs)
}
