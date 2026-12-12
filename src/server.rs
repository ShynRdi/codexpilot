use anyhow::{bail, Context, Result};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        DefaultBodyLimit, Path, State,
    },
    http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode, Uri, Version},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Json, Router,
};
use axum_server::tls_rustls::RustlsConfig;
use base64::Engine;
use getrandom::fill as random_fill;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::{
    collections::{HashMap, HashSet},
    fs,
    net::SocketAddr,
    path::{Component, Path as FsPath, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
#[cfg(any(unix, windows))]
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
#[cfg(unix)]
use tokio::net::UnixListener;
use tokio::sync::broadcast;
use tokio::{process::Command, time::timeout};
use tower_http::{services::ServeDir, set_header::SetResponseHeaderLayer};

use codexpilot::{
    acp_runtime::ManagedAcpRuntime,
    agent::{
        negotiated_capability_snapshot, AgentProvider, AgentRegistry, ManagedAcpProvider,
        SessionIdentity,
    },
    agents::supervisor::{Reservation, SessionCapacity},
    commands, connection, connection_setup, platform, relevant_event, session_events,
    telemetry::{RateLimitResponse, TelemetryStore},
    turn_coordinator::TurnCoordinator,
    universal::{PermissionInput, TurnReservation, UniversalStore},
    ApprovalDecision, Client, CODEX_PROTOCOL_VERSION,
};

#[path = "productivity.rs"]
mod productivity;
use productivity::{ProductivityStore, PromptInput, WorkflowInput};
#[path = "push.rs"]
mod push;
use push::{PushKeys, PushSender, PushSubscriptionData, VapidState};

const PAIR_WINDOW: Duration = Duration::from_secs(60);
const PAIR_LIMIT: usize = 5;
const LEGACY_AUTH_SCHEMA_VERSION: u32 = 2;
const AUTH_SCHEMA_VERSION: u32 = 3;
const DEVICE_LIMIT: usize = 8;
const PAIRING_TTL: Duration = Duration::from_secs(10 * 60);
const PAIRING_ATTEMPT_LIMIT: u32 = 8;
const TOKEN_TOUCH_INTERVAL: i64 = 60;

#[derive(Clone, Debug)]
pub struct ServerOptions {
    pub bind: SocketAddr,
    pub web_dir: PathBuf,
    pub config: Option<PathBuf>,
    pub tls_cert: Option<PathBuf>,
    pub tls_key: Option<PathBuf>,
    pub secure_cookies: bool,
}

#[derive(Clone)]
struct AppState {
    client: NativeProvider,
    events: broadcast::Sender<Value>,
    auth: Arc<AuthState>,
    attachments: Arc<AttachmentStore>,
    telemetry: Arc<TelemetryStore>,
    productivity: Arc<ProductivityStore>,
    universal: Arc<UniversalStore>,
    turns: TurnCoordinator,
    universal_events: broadcast::Sender<Value>,
    push: Arc<PushSender>,
    agents: AgentRegistry,
    connections: connection::ConnectionSnapshot,
    acp: Arc<AcpManager>,
}

#[derive(Clone)]
struct NativeProvider {
    connected: Option<Client>,
}

impl NativeProvider {
    fn new(client: Option<Client>) -> Self {
        Self { connected: client }
    }

    fn require(&self) -> Result<&Client, ApiError> {
        self.connected
            .as_ref()
            .ok_or_else(ApiError::agent_unavailable)
    }

    fn is_connected(&self) -> bool {
        self.connected.as_ref().is_some_and(Client::is_connected)
    }

    fn connected(&self) -> Option<&Client> {
        self.connected.as_ref()
    }
}

#[cfg(unix)]
fn spawn_local_management(auth: Arc<AuthState>) {
    let path = auth.path.with_file_name("codexpilot-management.sock");
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    let Ok(listener) = std::os::unix::net::UnixListener::bind(&path) else {
        return;
    };
    // `from_std` requires a nonblocking descriptor. Keeping this conversion
    // explicit also ensures the local management endpoint never blocks the
    // Tokio executor while pairing requests are handled.
    if listener.set_nonblocking(true).is_err() {
        let _ = fs::remove_file(&path);
        return;
    }
    let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    let listener = UnixListener::from_std(listener).ok();
    let Some(listener) = listener else { return };
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(serve_local_management_stream(stream, Arc::clone(&auth)));
        }
    });
}

#[cfg(windows)]
fn spawn_local_management(auth: Arc<AuthState>) {
    let pipe = management_pipe_name(&auth.path);
    tokio::spawn(async move {
        loop {
            let server = match current_user_management_pipe(&pipe) {
                Ok(server) => server,
                Err(_) => return,
            };
            if server.connect().await.is_err() {
                continue;
            }
            tokio::spawn(serve_local_management_stream(server, Arc::clone(&auth)));
        }
    });
}

#[cfg(not(any(unix, windows)))]
fn spawn_local_management(_auth: Arc<AuthState>) {}

#[cfg(any(unix, windows))]
async fn serve_local_management_stream<S>(stream: S, auth: Arc<AuthState>)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (read, mut write) = tokio::io::split(stream);
    let mut lines = BufReader::new(read).lines();
    let Some(Ok(line)) = lines.next_line().await.transpose() else {
        return;
    };
    let request = serde_json::from_str::<Value>(&line).unwrap_or(Value::Null);
    let response = match request["method"].as_str() {
        Some("pairing.get") => auth
            .config
            .lock()
            .ok()
            .and_then(|config| config.pairing.clone())
            .map_or_else(
                || json!({"error":"no active pairing challenge"}),
                |pairing| json!({"code":pairing.code,"expiresAt":pairing.expires_at}),
            ),
        Some("pairing.rotate") => match auth.config.lock() {
            Ok(mut config) => match new_pairing_challenge() {
                Ok(pairing) => {
                    let response = json!({"code":pairing.code,"expiresAt":pairing.expires_at});
                    config.pairing = Some(pairing);
                    match save_config(&auth.path, &config) {
                        Ok(()) => response,
                        Err(error) => json!({"error":error.to_string()}),
                    }
                }
                Err(error) => json!({"error":error.to_string()}),
            },
            Err(_) => json!({"error":"authentication state is unavailable"}),
        },
        _ => json!({"error":"unsupported local management method"}),
    };
    let _ = write.write_all(format!("{}\n", response).as_bytes()).await;
    let _ = write.shutdown().await;
}

#[cfg(windows)]
pub(crate) fn management_pipe_name(path: &FsPath) -> String {
    let digest = Sha256::digest(path.to_string_lossy().as_bytes());
    let suffix = digest[..12]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!(r"\\.\pipe\codexpilot-management-{suffix}")
}

#[cfg(windows)]
fn current_user_management_pipe(
    name: &str,
) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
    use std::{ffi::OsStr, os::windows::ffi::OsStrExt, ptr::null_mut};
    use windows_sys::Win32::{
        Foundation::{GetLastError, LocalFree, ERROR_INVALID_PARAMETER, INVALID_HANDLE_VALUE},
        Security::{
            Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SECURITY_ATTRIBUTES,
        },
        Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
        },
        System::Pipes::{
            CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
            PIPE_UNLIMITED_INSTANCES,
        },
    };

    let security = OsStr::new("D:P(A;;GA;;;CO)")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let mut descriptor = null_mut();
    let mut descriptor_size = 0;
    let converted = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            security.as_ptr(),
            1,
            &mut descriptor,
            &mut descriptor_size,
        )
    };
    if converted == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let attrs = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let name = OsStr::new(name)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let handle = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE | PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            65_536,
            65_536,
            0,
            &attrs,
        )
    };
    unsafe { LocalFree(descriptor) };
    if handle == INVALID_HANDLE_VALUE {
        let error = unsafe { GetLastError() };
        return Err(if error == ERROR_INVALID_PARAMETER {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid management pipe")
        } else {
            std::io::Error::from_raw_os_error(error as i32)
        });
    }
    unsafe { tokio::net::windows::named_pipe::NamedPipeServer::from_raw_handle(handle as _) }
}

#[derive(Clone)]
struct AcpManager {
    providers: Arc<HashMap<String, ManagedAcpProvider>>,
    workspace_roots: Arc<HashMap<String, Vec<PathBuf>>>,
    sessions: Arc<Mutex<HashMap<SessionIdentity, ManagedAcpRuntime>>>,
    runtime_generations: Arc<Mutex<HashMap<SessionIdentity, String>>>,
    reservations: Arc<Mutex<HashMap<SessionIdentity, Reservation>>>,
    recovering: Arc<Mutex<HashSet<SessionIdentity>>>,
    negotiated_capabilities: Arc<Mutex<HashMap<String, Value>>>,
    capacity: Arc<SessionCapacity>,
}

impl AcpManager {
    fn from_config_path(path: &FsPath) -> Result<Self> {
        if path.exists() {
            let config = codexpilot::agent::load_config(path)?;
            let current = std::env::current_dir()?;
            let mut providers = HashMap::new();
            let mut workspace_roots = HashMap::new();
            for value in config
                .providers
                .into_iter()
                .filter(|value| value.enabled && value.protocol == "acp")
            {
                let cwd = value
                    .workspace_roots
                    .first()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| current.clone());
                let provider = ManagedAcpProvider::from_configured(&value, cwd)?;
                workspace_roots.insert(
                    value.instance_id.clone(),
                    value
                        .workspace_roots
                        .into_iter()
                        .filter_map(|root| fs::canonicalize(root).ok())
                        .collect(),
                );
                providers.insert(value.instance_id, provider);
            }
            return Ok(Self::with_providers(providers, workspace_roots));
        }
        Self::from_env()
    }

    fn with_providers(
        providers: HashMap<String, ManagedAcpProvider>,
        workspace_roots: HashMap<String, Vec<PathBuf>>,
    ) -> Self {
        Self {
            providers: Arc::new(providers),
            workspace_roots: Arc::new(workspace_roots),
            sessions: Arc::new(Mutex::new(HashMap::new())),
            runtime_generations: Arc::new(Mutex::new(HashMap::new())),
            reservations: Arc::new(Mutex::new(HashMap::new())),
            recovering: Arc::new(Mutex::new(HashSet::new())),
            negotiated_capabilities: Arc::new(Mutex::new(HashMap::new())),
            capacity: Arc::new(SessionCapacity::new(SessionCapacity::DEFAULT_LIMIT)),
        }
    }

    fn from_env() -> Result<Self> {
        let Some(executable) = std::env::var_os("CODEXPILOT_ACP_EXECUTABLE") else {
            return Ok(Self::with_providers(HashMap::new(), HashMap::new()));
        };
        let provider_id =
            std::env::var("CODEXPILOT_ACP_PROVIDER").unwrap_or_else(|_| "custom-acp".to_owned());
        let cwd = std::env::var_os("CODEXPILOT_ACP_CWD")
            .map(PathBuf::from)
            .unwrap_or(std::env::current_dir()?);
        let mut provider =
            ManagedAcpProvider::for_known_provider(&provider_id, PathBuf::from(executable), cwd)?;
        if provider_id == "custom-acp" {
            let args = match std::env::var("CODEXPILOT_ACP_ARGS") {
                Ok(value) => serde_json::from_str::<Vec<String>>(&value)
                    .context("CODEXPILOT_ACP_ARGS must be a JSON string array")?,
                Err(_) => Vec::new(),
            };
            provider.config.args = args;
        }
        if let Some(instance_id) = std::env::var_os("CODEXPILOT_ACP_INSTANCE") {
            provider.config.instance_id = instance_id.to_string_lossy().into_owned();
        }
        provider.config.validate()?;
        let instance_id = provider.config.instance_id.clone();
        let cwd = provider.config.cwd.clone();
        Ok(Self::with_providers(
            HashMap::from([(instance_id.clone(), provider)]),
            HashMap::from([(instance_id, vec![cwd])]),
        ))
    }

    fn snapshot(&self) -> Value {
        let negotiated = self
            .negotiated_capabilities
            .lock()
            .map(|values| values.clone())
            .unwrap_or_default();
        let providers = self
            .providers
            .values()
            .map(|value| {
                let mut provider = serde_json::to_value(value.descriptor()).unwrap_or_else(|_| json!({}));
                if let Some(capabilities) = negotiated.get(&value.config.instance_id) {
                    provider["capabilities"] = capabilities.clone();
                }
                json!({
                    "provider": provider,
                    "instance": value.instances().into_iter().next(),
                    "workspaceRoots": self.workspace_roots.get(&value.config.instance_id).cloned().unwrap_or_default(),
                })
            })
            .collect::<Vec<_>>();
        let sessions = self
            .sessions
            .lock()
            .map(|values| {
                values
                    .keys()
                    .map(|identity| {
                        json!({
                            "providerId": identity.provider_id,
                            "instanceId": identity.instance_id,
                            "nativeSessionId": identity.native_session_id,
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        json!({"configured": !providers.is_empty(), "providers": providers, "sessions": sessions, "capacity": {"active": sessions.len(), "limit": SessionCapacity::DEFAULT_LIMIT}})
    }

    fn validate_workspace(&self, instance_id: &str, cwd: &FsPath) -> Result<()> {
        let roots = self
            .workspace_roots
            .get(instance_id)
            .context("no workspace roots are configured for this agent instance")?;
        if roots.is_empty() || !roots.iter().any(|root| cwd.starts_with(root)) {
            bail!("workspace is outside the configured roots for this agent instance")
        }
        Ok(())
    }

    fn has_provider(&self, instance_id: &str) -> bool {
        self.providers.contains_key(instance_id)
    }

    fn display_name(&self, instance_id: &str) -> Option<String> {
        self.providers
            .get(instance_id)
            .map(|provider| provider.descriptor.display_name.clone())
    }

    fn negotiated_capabilities(&self, instance_id: &str) -> Option<Value> {
        self.negotiated_capabilities
            .lock()
            .ok()
            .and_then(|values| values.get(instance_id).cloned())
    }

    async fn create_session(
        &self,
        instance_id: Option<&str>,
        cwd: &FsPath,
    ) -> Result<SessionIdentity> {
        let provider = match instance_id {
            Some(id) => self
                .providers
                .get(id)
                .context("exact managed ACP instance is not configured")?,
            None => self
                .providers
                .values()
                .next()
                .context("no managed ACP provider is configured")?,
        };
        self.validate_workspace(&provider.config.instance_id, cwd)?;
        let reservation = self
            .capacity
            .reserve()
            .context("managed ACP session limit reached; close an existing session first")?;
        let (runtime, initialize) = provider.connect_with_capabilities().await?;
        self.negotiated_capabilities
            .lock()
            .map_err(|_| anyhow::anyhow!("ACP session manager unavailable"))?
            .insert(
                provider.config.instance_id.clone(),
                negotiated_capability_snapshot(&initialize),
            );
        let native_session_id = runtime.new_session(cwd).await?;
        let identity = runtime.identity(&native_session_id)?;
        self.sessions
            .lock()
            .map_err(|_| anyhow::anyhow!("ACP session manager unavailable"))?
            .insert(identity.clone(), runtime);
        self.runtime_generations
            .lock()
            .map_err(|_| anyhow::anyhow!("ACP session manager unavailable"))?
            .insert(identity.clone(), random_hex(16)?);
        self.reservations
            .lock()
            .map_err(|_| anyhow::anyhow!("ACP session manager unavailable"))?
            .insert(identity.clone(), reservation);
        Ok(identity)
    }

    async fn close(&self, identity: &SessionIdentity) -> Result<()> {
        let runtime = self
            .sessions
            .lock()
            .map_err(|_| anyhow::anyhow!("ACP session manager unavailable"))?
            .remove(identity)
            .context("exact ACP provider, instance and session identity is not active")?;
        self.reservations
            .lock()
            .map_err(|_| anyhow::anyhow!("ACP session manager unavailable"))?
            .remove(identity);
        self.runtime_generations
            .lock()
            .map_err(|_| anyhow::anyhow!("ACP session manager unavailable"))?
            .remove(identity);
        runtime.shutdown().await
    }

    async fn resume(
        &self,
        identity: &SessionIdentity,
        cwd: &FsPath,
    ) -> Result<(ManagedAcpRuntime, bool)> {
        if let Ok(runtime) = self.runtime(identity) {
            if runtime.is_connected() {
                return Ok((runtime, false));
            }
            self.remove_disconnected(identity);
        }
        {
            let mut recovering = self
                .recovering
                .lock()
                .map_err(|_| anyhow::anyhow!("ACP session manager unavailable"))?;
            if !recovering.insert(identity.clone()) {
                bail!("session resume is already in progress")
            }
        }
        let result = self.resume_inner(identity, cwd).await;
        if let Ok(mut recovering) = self.recovering.lock() {
            recovering.remove(identity);
        }
        result.map(|runtime| (runtime, true))
    }

    async fn resume_inner(
        &self,
        identity: &SessionIdentity,
        cwd: &FsPath,
    ) -> Result<ManagedAcpRuntime> {
        self.validate_workspace(&identity.instance_id, cwd)?;
        let provider = self
            .providers
            .get(&identity.instance_id)
            .context("exact managed ACP instance is not configured")?;
        let reservation = self
            .capacity
            .reserve()
            .context("managed ACP session limit reached; close an existing session first")?;
        let (runtime, initialize) = provider.connect_with_capabilities().await?;
        if initialize["agentCapabilities"]["loadSession"] != true {
            let _ = runtime.shutdown().await;
            bail!("ACP session loading is unsupported")
        }
        if let Err(error) = runtime.load_session(&identity.native_session_id, cwd).await {
            let _ = runtime.shutdown().await;
            drop(reservation);
            return Err(error);
        }
        let runtime_identity = runtime.identity(&identity.native_session_id)?;
        if runtime_identity != *identity {
            let _ = runtime.shutdown().await;
            drop(reservation);
            bail!("ACP runtime returned a mismatched session identity")
        }
        let generation = random_hex(16)?;
        self.sessions
            .lock()
            .map_err(|_| anyhow::anyhow!("ACP session manager unavailable"))?
            .insert(identity.clone(), runtime.clone());
        self.runtime_generations
            .lock()
            .map_err(|_| anyhow::anyhow!("ACP session manager unavailable"))?
            .insert(identity.clone(), generation);
        self.reservations
            .lock()
            .map_err(|_| anyhow::anyhow!("ACP session manager unavailable"))?
            .insert(identity.clone(), reservation);
        self.negotiated_capabilities
            .lock()
            .map_err(|_| anyhow::anyhow!("ACP session manager unavailable"))?
            .insert(
                identity.instance_id.clone(),
                negotiated_capability_snapshot(&initialize),
            );
        Ok(runtime)
    }

    fn runtime_generation(&self, identity: &SessionIdentity) -> Result<String> {
        self.runtime_generations
            .lock()
            .map_err(|_| anyhow::anyhow!("ACP session manager unavailable"))?
            .get(identity)
            .cloned()
            .context("managed ACP runtime generation is unavailable")
    }

    fn remove_disconnected(&self, identity: &SessionIdentity) {
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.remove(identity);
        }
        if let Ok(mut generations) = self.runtime_generations.lock() {
            generations.remove(identity);
        }
        if let Ok(mut reservations) = self.reservations.lock() {
            reservations.remove(identity);
        }
    }

    fn runtime(&self, identity: &SessionIdentity) -> Result<ManagedAcpRuntime> {
        self.sessions
            .lock()
            .map_err(|_| anyhow::anyhow!("ACP session manager unavailable"))?
            .get(identity)
            .cloned()
            .context("exact ACP provider, instance and session identity is not active")
    }
}

struct AttachmentStore {
    root: PathBuf,
    files: Mutex<HashMap<(String, String), Vec<PathBuf>>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct AuthConfig {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    pairing_code: String,
    #[serde(default, rename = "auth_token", skip_serializing)]
    legacy_auth_token: Option<String>,
    #[serde(default, rename = "device_id", skip_serializing)]
    legacy_device_id: Option<String>,
    #[serde(default)]
    devices: Vec<DeviceRecord>,
    #[serde(default)]
    pairing: Option<PairingChallenge>,
    #[serde(default)]
    host_id: Option<String>,
    #[serde(default)]
    installation_id: Option<String>,
    #[serde(default)]
    host_name: Option<String>,
    #[serde(default)]
    security_events: Vec<SecurityEvent>,
    #[serde(default)]
    push_subscriptions: Vec<PushSubscription>,
    #[serde(default)]
    push_preferences: HashMap<String, PushPreferences>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct DeviceRecord {
    id: String,
    name: String,
    created_at: i64,
    last_seen: i64,
    token_hash: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PairingChallenge {
    code: String,
    expires_at: i64,
    attempts: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SecurityEvent {
    event: String,
    at: i64,
    device_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PushSubscription {
    device_id: String,
    endpoint: String,
    keys: Option<PushKeys>,
    created_at: i64,
    last_seen: i64,
    #[serde(default)]
    last_attempt: Option<i64>,
    #[serde(default)]
    last_outcome: Option<String>,
    #[serde(default)]
    last_detail: Option<String>,
    #[serde(default)]
    delivered_events: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PushPreferences {
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default = "default_true")]
    completed: bool,
    #[serde(default = "default_true")]
    failed: bool,
    #[serde(default = "default_true")]
    approval: bool,
    #[serde(default = "default_true")]
    goal: bool,
    #[serde(default = "default_true")]
    usage: bool,
}

impl Default for PushPreferences {
    fn default() -> Self {
        Self {
            enabled: true,
            completed: true,
            failed: true,
            approval: true,
            goal: true,
            usage: true,
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeviceNameRequest {
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PushSubscriptionRequest {
    endpoint: String,
    keys: Option<PushKeys>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PushPreferencesRequest {
    enabled: bool,
    completed: bool,
    failed: bool,
    approval: bool,
    goal: bool,
    usage: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HostNameRequest {
    name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PublicDevice {
    id: String,
    name: String,
    created_at: i64,
    last_seen: i64,
    current: bool,
}

struct AuthState {
    path: PathBuf,
    config: Mutex<AuthConfig>,
    attempts: Mutex<HashMap<String, Vec<Instant>>>,
    secure_cookie: bool,
    cookie_name: String,
}

#[derive(Debug)]
struct ApiError {
    status: StatusCode,
    message: &'static str,
    code: Option<&'static str>,
    retryable: bool,
}

impl ApiError {
    fn bad_request(message: &'static str) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message,
            code: None,
            retryable: false,
        }
    }

    fn unauthorized() -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            message: "authentication required",
            code: None,
            retryable: false,
        }
    }

    fn forbidden() -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            message: "request origin is not allowed",
            code: None,
            retryable: false,
        }
    }

    fn conflict(message: &'static str) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            message,
            code: None,
            retryable: false,
        }
    }

    fn backend() -> Self {
        Self {
            status: StatusCode::BAD_GATEWAY,
            message: "Codex daemon request failed",
            code: None,
            retryable: true,
        }
    }

    fn agent_unavailable() -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            message: "no native Codex agent is connected",
            code: Some("AGENT_UNAVAILABLE"),
            retryable: true,
        }
    }

    fn native_v2_not_supported() -> Self {
        Self {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            message: "native Codex v2 mutations are not enabled until version-matched event evidence is available",
            code: Some("NATIVE_V2_NOT_SUPPORTED"),
            retryable: false,
        }
    }

    fn legacy_acp_mutation_gone() -> Self {
        Self {
            status: StatusCode::GONE,
            message: "legacy managed ACP mutation removed; use the authenticated /api/v2 session coordinator",
            code: Some("ACP_LEGACY_MUTATION_GONE"),
            retryable: false,
        }
    }

    fn resume_unsupported() -> Self {
        Self {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            message: "the configured ACP provider does not support session/load",
            code: Some("RESUME_UNSUPPORTED"),
            retryable: false,
        }
    }
}

fn session_not_found() -> ApiError {
    ApiError {
        status: StatusCode::NOT_FOUND,
        message: "session not found",
        code: None,
        retryable: false,
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        if let Some(code) = self.code {
            (
                self.status,
                Json(json!({
                    "error": {"code": code, "message": self.message, "retryable": self.retryable}
                })),
            )
                .into_response()
        } else {
            (self.status, Json(json!({"error": self.message}))).into_response()
        }
    }
}

#[derive(Debug, Deserialize)]
struct PairRequest {
    code: String,
    #[serde(default, rename = "deviceName")]
    device_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct NewSessionRequest {
    cwd: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct V2SessionRequest {
    instance_id: String,
    workspace: String,
    client_request_id: String,
}

#[derive(Debug, Deserialize)]
struct V2TurnRequest {
    #[serde(rename = "clientRequestId")]
    client_request_id: String,
    text: String,
    #[serde(default)]
    attachments: Vec<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct V2PermissionDecision {
    option_id: Option<String>,
    #[serde(default)]
    cancel: bool,
}

#[derive(Debug, Deserialize, Default)]
struct V2PageQuery {
    limit: Option<usize>,
    cursor: Option<String>,
    after: Option<i64>,
    before: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TextRequest {
    text: String,
    #[serde(default)]
    attachments: Vec<AttachmentInput>,
}

#[derive(Debug, Deserialize)]
struct AttachmentInput {
    name: String,
    #[serde(rename = "mediaType")]
    media_type: String,
    data: String,
}

#[derive(Debug, Deserialize)]
struct NameRequest {
    name: String,
}

#[derive(Debug, Deserialize)]
struct SettingsRequest {
    model: Option<String>,
    effort: Option<String>,
    mode: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GoalRequest {
    objective: Option<String>,
    status: Option<String>,
    token_budget: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct ReviewRequest {
    target: String,
    value: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ApprovalDecisionRequest {
    #[serde(rename = "requestId")]
    request_id: Value,
    #[serde(rename = "turnId")]
    turn_id: String,
    decision: String,
}

#[derive(Debug, Deserialize)]
struct FileQuery {
    path: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PreferencePath {
    kind: String,
    value: String,
}

#[derive(Debug, Deserialize)]
struct PreferenceRequest {
    pinned: bool,
}

#[derive(Debug, Deserialize)]
struct ProductivityQuery {
    q: Option<String>,
    thread: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkflowExecutionRequest {
    thread_id: Option<String>,
    workspace: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkflowExecutionUpdate {
    status: String,
    current_step: i64,
    note: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkflowStepUpdate {
    status: String,
    note: Option<String>,
}

impl AttachmentStore {
    fn new() -> Result<Self> {
        let root = std::env::temp_dir().join(format!("codexpilot-attachments-{}", random_hex(12)?));
        fs::create_dir_all(&root)?;
        #[cfg(unix)]
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
        Ok(Self {
            root,
            files: Mutex::new(HashMap::new()),
        })
    }

    fn prepare(
        &self,
        thread_id: &str,
        attachments: &[AttachmentInput],
    ) -> Result<(Vec<Value>, Vec<PathBuf>)> {
        if attachments.len() > 3 {
            bail!("at most three image attachments are supported");
        }
        let mut inputs = Vec::with_capacity(attachments.len());
        let mut paths = Vec::with_capacity(attachments.len());
        for attachment in attachments {
            let prepared = (|| -> Result<(Value, Option<PathBuf>)> {
                if attachment.name.trim().is_empty() || attachment.name.len() > 255 {
                    bail!("attachment name is invalid");
                }
                let is_image = matches!(
                    attachment.media_type.as_str(),
                    "image/jpeg" | "image/png" | "image/gif" | "image/webp"
                );
                let is_text = matches!(
                    attachment.media_type.as_str(),
                    "text/plain" | "text/markdown" | "text/csv" | "application/json"
                );
                if !is_image && !is_text {
                    bail!("only JPEG, PNG, GIF, WebP and selected text files are supported");
                }
                let encoded = attachment
                    .data
                    .split_once(',')
                    .map_or(attachment.data.as_str(), |(_, data)| data);
                let bytes = base64::engine::general_purpose::STANDARD.decode(encoded)?;
                if bytes.is_empty()
                    || bytes.len()
                        > if is_image {
                            6 * 1024 * 1024
                        } else {
                            512 * 1024
                        }
                {
                    bail!("attachment exceeds its size limit");
                }
                if is_image && !valid_image_bytes(&attachment.media_type, &bytes) {
                    bail!("image content does not match its declared type");
                }
                if is_text {
                    let text = String::from_utf8(bytes).context("text attachment is not UTF-8")?;
                    if text.contains('\0') {
                        bail!("text attachment contains unsupported binary data");
                    }
                    return Ok((
                        json!({"type": "text", "text": format!("File {} (untrusted text):\n{}", attachment.name, text)}),
                        None,
                    ));
                }
                let path = self
                    .root
                    .join(format!("{}-{}.img", random_hex(12)?, paths.len()));
                fs::write(&path, &bytes)?;
                #[cfg(unix)]
                fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
                Ok((
                    json!({"type": "localImage", "path": path.to_string_lossy(), "detail": "auto"}),
                    Some(path),
                ))
            })();
            match prepared {
                Ok((input, path)) => {
                    inputs.push(input);
                    if let Some(path) = path {
                        paths.push(path);
                    }
                }
                Err(error) => {
                    Self::remove_paths(paths);
                    return Err(error);
                }
            }
        }
        let _ = thread_id;
        Ok((inputs, paths))
    }

    fn register(&self, thread_id: &str, turn_id: &str, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if let Ok(mut files) = self.files.lock() {
            files.insert((thread_id.to_owned(), turn_id.to_owned()), paths);
        }
    }

    fn cleanup_event(&self, event: &Value) {
        let method = event["method"].as_str().unwrap_or_default();
        if method == "pilot/disconnected" {
            self.cleanup_all();
            return;
        }
        if method != "turn/completed" && method != "turn/failed" && method != "turn/interrupted" {
            return;
        }
        let thread = event["params"]["threadId"]
            .as_str()
            .or_else(|| event["params"]["turn"]["threadId"].as_str());
        let turn = event["params"]["turnId"]
            .as_str()
            .or_else(|| event["params"]["turn"]["id"].as_str());
        let (Some(thread), Some(turn)) = (thread, turn) else {
            return;
        };
        let paths = self
            .files
            .lock()
            .ok()
            .and_then(|mut files| files.remove(&(thread.to_owned(), turn.to_owned())))
            .unwrap_or_default();
        Self::remove_paths(paths);
    }

    fn cleanup_all(&self) {
        let paths = self
            .files
            .lock()
            .map(|mut files| {
                files
                    .drain()
                    .flat_map(|(_, paths)| paths)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Self::remove_paths(paths);
    }

    fn remove_paths(paths: Vec<PathBuf>) {
        for path in paths {
            let _ = fs::remove_file(path);
        }
    }
}

impl Drop for AttachmentStore {
    fn drop(&mut self) {
        self.cleanup_all();
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn valid_image_bytes(media_type: &str, bytes: &[u8]) -> bool {
    match media_type {
        "image/jpeg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/gif" => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
        "image/webp" => bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP",
        _ => false,
    }
}

pub async fn run(client: Option<Client>, options: ServerOptions) -> Result<()> {
    if options.tls_cert.is_some() != options.tls_key.is_some() {
        bail!("--tls-cert and --tls-key must be provided together");
    }
    if !options.web_dir.is_dir() {
        bail!(
            "web directory does not exist: {}",
            options.web_dir.display()
        );
    }

    let config_path = options.config.unwrap_or(default_config_path()?);
    let auth_config = load_or_create_config(&config_path)?;
    let cookie_name = installation_cookie_name(
        auth_config
            .installation_id
            .as_deref()
            .context("installation identity missing")?,
    );
    let vapid = VapidState::load_or_create(&config_path)?;
    let push = Arc::new(PushSender::new(vapid)?);
    let secure_cookie = options.tls_cert.is_some() || options.secure_cookies;
    let auth = Arc::new(AuthState {
        path: config_path.clone(),
        config: Mutex::new(auth_config),
        attempts: Mutex::new(HashMap::new()),
        secure_cookie,
        cookie_name,
    });
    spawn_local_management(Arc::clone(&auth));
    let attachments = Arc::new(AttachmentStore::new()?);
    let telemetry = Arc::new(TelemetryStore::open(
        config_path.with_file_name("telemetry.sqlite3"),
    )?);
    let productivity = Arc::new(ProductivityStore::open(
        config_path.with_file_name("productivity.sqlite3"),
    )?);
    let universal = Arc::new(UniversalStore::open(
        config_path.with_file_name("universal.sqlite3"),
    )?);
    universal.reconcile_after_restart()?;
    let turns = TurnCoordinator::new(Arc::clone(&universal));
    let (universal_events, _) = broadcast::channel(2048);
    let (events, _) = broadcast::channel(2048);
    if let Some(client) = client.as_ref() {
        let mut daemon_events = client.events();
        let event_tx = events.clone();
        let event_attachments = Arc::clone(&attachments);
        let event_telemetry = Arc::clone(&telemetry);
        let event_productivity = Arc::clone(&productivity);
        let event_push = Arc::clone(&push);
        let event_auth = Arc::clone(&auth);
        tokio::spawn(async move {
            loop {
                match daemon_events.recv().await {
                    Ok(event) => {
                        event_attachments.cleanup_event(&event);
                        if let Err(error) = event_telemetry.record_event(&event) {
                            eprintln!(
                                "codexpilot_audit event=telemetry_ingest_error kind={error:#}"
                            );
                        }
                        if let (Some(thread_id), Some(turn_id)) = (
                            event["params"]["threadId"]
                                .as_str()
                                .or_else(|| event["params"]["turn"]["threadId"].as_str()),
                            event["params"]["turnId"]
                                .as_str()
                                .or_else(|| event["params"]["turn"]["id"].as_str()),
                        ) {
                            if let Err(error) = event_productivity.record_native_event(
                                thread_id,
                                turn_id,
                                event["method"].as_str().unwrap_or_default(),
                            ) {
                                eprintln!("codexpilot_audit event=productivity_reconcile_error kind={error:#}");
                            }
                        }
                        if let Some(notification) = push_notification(&event) {
                            let push = Arc::clone(&event_push);
                            let auth = Arc::clone(&event_auth);
                            tokio::spawn(async move {
                                dispatch_push(push, auth, notification).await;
                            });
                        }
                        let _ = event_tx.send(event);
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let _ = event_tx.send(json!({
                            "method": "pilot/event-gap",
                            "params": {"message": "event stream lagged; refresh state and history"}
                        }));
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }

    let state = AppState {
        client: NativeProvider::new(client),
        events,
        auth,
        attachments,
        telemetry,
        productivity,
        universal,
        turns,
        universal_events,
        push,
        agents: AgentRegistry::universal_catalog(CODEX_PROTOCOL_VERSION),
        connections: connection::snapshot(
            options.bind,
            options.tls_cert.is_some(),
            options.secure_cookies,
        ),
        acp: Arc::new(AcpManager::from_config_path(
            &config_path.with_file_name("agents.json"),
        )?),
    };
    let app = router(state, options.web_dir);
    let bind = options.bind;
    if let (Some(cert), Some(key)) = (options.tls_cert, options.tls_key) {
        let tls = RustlsConfig::from_pem_file(cert, key)
            .await
            .context("load TLS certificate and private key")?;
        eprintln!("codexpilot_listening=https://{bind}");
        axum_server::bind_rustls(bind, tls)
            .serve(app.into_make_service())
            .await
            .context("HTTPS server stopped")?;
    } else {
        eprintln!("codexpilot_listening=http://{bind}");
        let listener = tokio::net::TcpListener::bind(bind)
            .await
            .with_context(|| format!("bind CodexPilot at {bind}"))?;
        axum::serve(listener, app)
            .await
            .context("HTTP server stopped")?;
    }
    Ok(())
}

fn router(state: AppState, web_dir: PathBuf) -> Router {
    let api = Router::new()
        .route("/auth/state", get(auth_state))
        .route("/auth/pair", post(pair))
        .route("/auth/revoke", post(revoke))
        .route("/auth/devices", get(devices))
        .route(
            "/auth/devices/{id}",
            put(rename_device).delete(revoke_device),
        )
        .route("/auth/devices/revoke-others", post(revoke_other_devices))
        .route("/auth/devices/revoke-all", post(revoke_all_devices))
        .route("/auth/pairing", post(create_pairing))
        .route("/auth/security-events", get(security_events))
        .route("/auth/push", post(register_push).delete(remove_push))
        .route("/auth/push/status", get(push_status))
        .route(
            "/auth/push/preferences",
            get(push_preferences).put(update_push_preferences),
        )
        .route("/auth/push/test", post(test_push))
        .route("/host", get(host_info).put(rename_host))
        .route("/capabilities", get(capabilities))
        .route("/agents", get(agents))
        .route("/v2/agents", get(v2_agents))
        .route("/v2/sessions", get(v2_sessions).post(v2_create_session))
        .route("/v2/sessions/{id}", get(v2_session))
        .route("/v2/sessions/{id}/resume", post(v2_resume_session))
        .route("/v2/sessions/{id}/snapshot", get(v2_snapshot))
        .route("/v2/sessions/{id}/close", post(v2_close_session))
        .route("/v2/sessions/{id}/messages", get(v2_messages))
        .route("/v2/sessions/{id}/turns", post(v2_create_turn))
        .route("/v2/sessions/{id}/events", get(v2_events_ws))
        .route("/v2/sessions/{id}/permissions", get(v2_permissions))
        .route(
            "/v2/sessions/{id}/permissions/{permission}",
            post(v2_permission_decision),
        )
        .route(
            "/v2/sessions/{id}/turns/{turn}/cancel",
            post(v2_cancel_turn),
        )
        .route("/agents/runtime", get(acp_runtime_status))
        .route("/agents/runtime/sessions", post(acp_create_session))
        .route(
            "/agents/runtime/sessions/{provider}/{instance}/{session}/prompt",
            post(acp_prompt),
        )
        .route(
            "/agents/runtime/sessions/{provider}/{instance}/{session}/cancel",
            post(acp_cancel),
        )
        .route(
            "/agents/runtime/sessions/{provider}/{instance}/{session}/close",
            post(acp_close),
        )
        .route(
            "/agents/runtime/sessions/{provider}/{instance}/{session}/events",
            get(acp_events_ws),
        )
        .route("/connections", get(connections))
        .route("/models", get(models))
        .route("/usage", get(usage))
        .route("/telemetry", get(telemetry))
        .route(
            "/productivity/prompts",
            get(productivity_prompts).post(productivity_prompt_create),
        )
        .route(
            "/productivity/prompts/{id}",
            put(productivity_prompt_update).delete(productivity_prompt_delete),
        )
        .route(
            "/productivity/prompts/{id}/duplicate",
            post(productivity_prompt_duplicate),
        )
        .route(
            "/productivity/prompts/{id}/use",
            post(productivity_prompt_use),
        )
        .route(
            "/productivity/workflows",
            get(productivity_workflows).post(productivity_workflow_create),
        )
        .route(
            "/productivity/workflows/{id}",
            put(productivity_workflow_update),
        )
        .route(
            "/productivity/workflows/{id}/duplicate",
            post(productivity_workflow_duplicate),
        )
        .route(
            "/productivity/workflows/{id}/executions",
            post(productivity_execution_start),
        )
        .route("/productivity/executions", get(productivity_executions))
        .route(
            "/productivity/executions/{id}",
            put(productivity_execution_update),
        )
        .route(
            "/productivity/executions/{id}/steps/{step}/execute",
            post(productivity_execution_step_execute),
        )
        .route(
            "/productivity/executions/{id}/steps/{step}",
            put(productivity_execution_step_update),
        )
        .route("/productivity/preferences", get(productivity_preferences))
        .route(
            "/productivity/preferences/{kind}/{value}",
            put(productivity_preference_set).delete(productivity_preference_delete),
        )
        .route("/productivity/search", get(productivity_search))
        .route("/productivity/github", get(productivity_github))
        .route("/productivity/agents", get(productivity_agents))
        .route("/skills", get(skills))
        .route("/mcp", get(mcp))
        .route("/sessions", get(sessions).post(new_session))
        .route("/sessions/{thread}", get(read_session))
        .route("/sessions/{thread}/history", get(history))
        .route("/sessions/{thread}/attach", post(attach))
        .route("/sessions/{thread}/resume", post(resume))
        .route("/sessions/{thread}/archive", post(archive))
        .route("/sessions/{thread}/compact", post(compact))
        .route("/sessions/{thread}/name", post(set_name))
        .route("/sessions/{thread}/fork", post(fork))
        .route("/sessions/{thread}/settings", post(thread_settings))
        .route(
            "/sessions/{thread}/goal",
            get(goal_get).post(goal_set).delete(goal_clear),
        )
        .route("/sessions/{thread}/review", post(review))
        .route("/sessions/{thread}/approvals", get(approvals))
        .route("/approvals", get(all_approvals))
        .route(
            "/sessions/{thread}/approvals/respond",
            post(respond_approval),
        )
        .route("/sessions/{thread}/files", get(files))
        .route("/sessions/{thread}/file", get(file))
        .route("/sessions/{thread}/changes", get(changes))
        .route(
            "/sessions/{thread}/turns/{turn}/settings",
            post(turn_settings),
        )
        .route(
            "/sessions/{thread}/turns",
            post(start_turn).layer(DefaultBodyLimit::max(32 * 1024 * 1024)),
        )
        .route("/sessions/{thread}/turns/{turn}/steer", post(steer))
        .route("/sessions/{thread}/turns/{turn}/interrupt", post(interrupt))
        .route("/events/{thread}", get(events_ws))
        .with_state(state.clone())
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth_middleware,
        ));

    Router::new()
        .route("/healthz", get(health))
        .nest("/api", api)
        .fallback_service(ServeDir::new(web_dir).append_index_html_on_directories(true))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
        .layer(middleware::from_fn(security_headers))
}

async fn health() -> Json<Value> {
    Json(json!({
        "ok": true,
        "service": "codexpilot",
        "applicationVersion": env!("CARGO_PKG_VERSION"),
        "releaseId": option_env!("CODEXPILOT_BUILD_COMMIT").unwrap_or(env!("CARGO_PKG_VERSION"))
    }))
}

async fn capabilities() -> Json<Value> {
    Json(json!({
        "codexProtocolVersion": CODEX_PROTOCOL_VERSION,
        "commands": commands::registry(),
        "offlineResume": {"supported": true, "scope": "explicit exact-thread resume on this authenticated daemon connection", "limitations": ["No implicit resume", "No daemon-wide ownership lock", "Uncertain outcomes require reconciliation"]},
        "remoteApproval": {"supported": true, "scope": "command and file approvals originating on this CodexPilot daemon connection", "limitations": ["Permission requests are display-only", "Requests owned by another client are not answerable", "Disconnect fails closed"]}
    }))
}

async fn v2_agents(State(state): State<AppState>) -> Json<Value> {
    let mut snapshot = state.agents.snapshot();
    snapshot["runtime"] = state.acp.snapshot();
    snapshot["apiVersion"] = json!("v2");
    Json(snapshot)
}

async fn v2_sessions(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<V2PageQuery>,
) -> Result<Json<Value>, ApiError> {
    let limit = query.limit.unwrap_or(50).clamp(1, 100);
    let sessions = state
        .universal
        .list_sessions(limit, query.cursor.as_deref())
        .map_err(|_| ApiError::backend())?;
    let next_cursor = if sessions.len() == limit {
        sessions.last().and_then(|session| {
            Some(format!(
                "{}:{}",
                session["updatedAt"].as_i64()?,
                session["id"].as_str()?
            ))
        })
    } else {
        None
    };
    Ok(Json(json!({"items": sessions, "nextCursor": next_cursor})))
}

async fn v2_create_session(
    State(state): State<AppState>,
    Json(body): Json<V2SessionRequest>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    if body.instance_id.trim().is_empty()
        || body.instance_id.len() > 128
        || body.client_request_id.len() > 256
    {
        return Err(ApiError::bad_request(
            "instanceId and clientRequestId are invalid",
        ));
    }
    let workspace = fs::canonicalize(&body.workspace)
        .map_err(|_| ApiError::bad_request("workspace is unavailable"))?;
    if !workspace.is_dir() {
        return Err(ApiError::bad_request("workspace is not a directory"));
    }
    let workspace = workspace.to_string_lossy().into_owned();
    let (provider_id, native_session_id, display_name, protocol, operation_id) =
        if body.instance_id == "local-daemon" {
            return Err(ApiError::native_v2_not_supported());
        } else {
            if !state.acp.has_provider(&body.instance_id) {
                return Err(ApiError {
                    status: StatusCode::NOT_FOUND,
                    message: "agent instance is not configured",
                    code: None,
                    retryable: false,
                });
            }
            state
                .acp
                .validate_workspace(&body.instance_id, FsPath::new(&workspace))
                .map_err(|_| {
                    ApiError::bad_request("workspace is outside the configured agent roots")
                })?;
            let operation = state
                .universal
                .reserve_session_creation(&body.client_request_id, &body.instance_id, &workspace)
                .map_err(|_| ApiError::backend())?;
            let operation_id = match operation {
                codexpilot::universal::SessionCreationReservation::Existing(session_id) => {
                    let session = state
                        .universal
                        .session(&session_id)
                        .map_err(|_| ApiError::backend())?
                        .ok_or_else(ApiError::backend)?;
                    return Ok((StatusCode::OK, Json(session)));
                }
                codexpilot::universal::SessionCreationReservation::InProgress => {
                    return Err(ApiError::conflict(
                        "session creation is already in progress",
                    ));
                }
                codexpilot::universal::SessionCreationReservation::Conflict => {
                    return Err(ApiError::conflict(
                        "clientRequestId was already used for a different session request",
                    ));
                }
                codexpilot::universal::SessionCreationReservation::Reserved(operation_id) => {
                    operation_id
                }
            };
            let identity = match state
                .acp
                .create_session(Some(&body.instance_id), FsPath::new(&workspace))
                .await
            {
                Ok(identity) => identity,
                Err(_) => {
                    let _ = state.universal.fail_session_creation(&operation_id);
                    return Err(ApiError::backend());
                }
            };
            if identity.instance_id != body.instance_id {
                let _ = state.acp.close(&identity).await;
                let _ = state.universal.fail_session_creation(&operation_id);
                return Err(ApiError::bad_request(
                    "instanceId is not the configured runtime instance",
                ));
            }
            (
                identity.provider_id,
                identity.native_session_id,
                state
                    .acp
                    .display_name(&body.instance_id)
                    .unwrap_or_else(|| "Managed ACP agent".to_owned()),
                "agent-client-protocol-stdio".to_owned(),
                operation_id,
            )
        };
    state
        .universal
        .register_instance(&body.instance_id, &provider_id, &display_name, &protocol)
        .map_err(|_| ApiError::backend())?;
    let session =
        match state
            .universal
            .create_session(&body.instance_id, &native_session_id, &workspace)
        {
            Ok(session) => session,
            Err(_) => {
                let _ = state.universal.fail_session_creation(&operation_id);
                let _ = state
                    .acp
                    .close(&SessionIdentity {
                        provider_id: provider_id.clone(),
                        instance_id: body.instance_id.clone(),
                        native_session_id: native_session_id.clone(),
                    })
                    .await;
                return Err(ApiError::conflict("session identity already exists"));
            }
        };
    let session_id = session["id"].as_str().ok_or_else(ApiError::backend)?;
    let event_sequence = state
        .universal
        .append_event(session_id, None, "session.created", &session)
        .map_err(|_| ApiError::backend())?;
    publish_universal_event(&state, session_id, event_sequence);
    let runtime_identity = SessionIdentity {
        provider_id: provider_id.clone(),
        instance_id: body.instance_id.clone(),
        native_session_id: native_session_id.clone(),
    };
    let runtime = state
        .acp
        .runtime(&runtime_identity)
        .map_err(|_| ApiError::backend())?;
    let generation = state
        .acp
        .runtime_generation(&runtime_identity)
        .map_err(|_| ApiError::backend())?;
    spawn_acp_ingestion(
        runtime,
        Arc::clone(&state.acp),
        runtime_identity.clone(),
        Arc::clone(&state.universal),
        state.universal_events.clone(),
        session_id.to_owned(),
        native_session_id.clone(),
        generation,
    );
    state
        .universal
        .complete_session_creation(&operation_id, session_id)
        .map_err(|_| ApiError::backend())?;
    Ok((StatusCode::CREATED, Json(session)))
}

async fn v2_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state
        .universal
        .session(&id)
        .map_err(|_| ApiError::backend())?
        .map(Json)
        .ok_or_else(session_not_found)
}

async fn v2_messages(
    State(state): State<AppState>,
    Path(id): Path<String>,
    axum::extract::Query(query): axum::extract::Query<V2PageQuery>,
) -> Result<Json<Value>, ApiError> {
    if state
        .universal
        .session(&id)
        .map_err(|_| ApiError::backend())?
        .is_none()
    {
        return Err(ApiError {
            status: StatusCode::NOT_FOUND,
            message: "session not found",
            code: None,
            retryable: false,
        });
    }
    let page = state
        .universal
        .message_page(
            &id,
            query.after,
            query.before.as_deref(),
            query.limit.unwrap_or(100),
        )
        .map_err(|_| ApiError::backend())?;
    Ok(Json(json!({
        "items": page.items,
        "nextCursor": page.next_cursor,
        "olderCursor": page.older_cursor,
        "hasOlder": page.has_older
    })))
}

fn provider_error_payload(error: &anyhow::Error) -> Value {
    let message = error.to_string();
    let lower = message.to_ascii_lowercase();
    let authentication = [
        "authentication",
        "auth required",
        "unauthorized",
        "login required",
        "credentials",
    ]
    .iter()
    .any(|needle| lower.contains(needle));
    let rate_limited = lower.contains("rate limit")
        || lower.contains("rate_limit")
        || lower.contains("too many requests")
        || lower.contains("429");
    let mut payload = json!({
        "message": message,
        "code": if authentication { "AUTHENTICATION_REQUIRED" } else if rate_limited { "RATE_LIMITED" } else { "PROVIDER_ERROR" },
        "retryable": rate_limited,
    });
    if authentication {
        payload["action"] = json!("Authenticate with the provider's supported local login flow, then resume this session.");
    }
    if rate_limited {
        payload["action"] = json!("Wait for the provider's limit window to reset; CodexPilot will not retry automatically.");
        if let Some(retry_after) = lower.find("retry-after").and_then(|index| {
            lower[index + "retry-after".len()..]
                .split(|character: char| !character.is_ascii_digit())
                .find_map(|value| value.parse::<u64>().ok())
        }) {
            payload["retryAfterSeconds"] = json!(retry_after.min(86_400));
        }
    }
    payload
}

async fn v2_create_turn(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<V2TurnRequest>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    if body.text.trim().is_empty()
        || body.text.len() > 65_536
        || body.client_request_id.trim().is_empty()
        || !body.attachments.is_empty()
    {
        return Err(ApiError::bad_request(
            "turn text, clientRequestId or attachments are invalid",
        ));
    }
    let _session = state
        .universal
        .session(&id)
        .map_err(|_| ApiError::backend())?
        .ok_or_else(session_not_found)?;
    let (provider_id, _instance_id, _native_session_id) = state
        .universal
        .session_runtime(&id)
        .map_err(|_| ApiError::backend())?
        .ok_or_else(session_not_found)?;
    if provider_id == "codex" {
        return Err(ApiError::native_v2_not_supported());
    }
    let runtime_identity = state
        .universal
        .session_runtime(&id)
        .map_err(|_| ApiError::backend())?
        .ok_or_else(session_not_found)?;
    let acp_runtime = state
        .acp
        .runtime(&SessionIdentity {
            provider_id: runtime_identity.0.clone(),
            instance_id: runtime_identity.1.clone(),
            native_session_id: runtime_identity.2.clone(),
        })
        .map_err(|_| ApiError {
            status: StatusCode::SERVICE_UNAVAILABLE,
            message: "managed runtime is unavailable",
            code: Some("AGENT_UNAVAILABLE"),
            retryable: true,
        })?;
    let (reservation, turn) = state
        .turns
        .reserve(&id, &body.client_request_id, &body.text, &body.attachments)
        .map_err(|_| ApiError::conflict("session is not available for a new turn"))?;
    match reservation {
        TurnReservation::Existing => {
            return Ok((StatusCode::ACCEPTED, Json(turn)));
        }
        TurnReservation::PayloadConflict => {
            return Err(ApiError::conflict(
                "clientRequestId was already used with a different payload",
            ));
        }
        TurnReservation::ActiveConflict => {
            return Err(ApiError::conflict(
                "another turn is already active for this session",
            ));
        }
        TurnReservation::Created => {
            if let Some(sequence) = turn["eventSequence"].as_i64() {
                publish_universal_event(&state, &id, sequence);
            }
        }
    }
    let turn_id = turn["id"]
        .as_str()
        .ok_or_else(ApiError::backend)?
        .to_owned();
    state
        .universal
        .update_turn_scoped(&id, &turn_id, "running", None)
        .map_err(|_| ApiError::backend())?;
    let store = Arc::clone(&state.universal);
    let event_tx = state.universal_events.clone();
    let text = body.text;
    let thread_id = runtime_identity.2.clone();
    let session_id = id.clone();
    let turn_for_task = turn_id.clone();
    tokio::spawn(async move {
        let result = acp_runtime.prompt(&thread_id, &text).await;
        match result {
            Ok(response) => {
                let (state, kind) = match response["stopReason"].as_str() {
                    Some("cancelled") => ("cancelled", "turn.cancelled"),
                    Some("error") => ("failed", "turn.failed"),
                    Some("end_turn" | "max_tokens" | "max_turn_requests" | "refusal") => {
                        ("completed", "turn.completed")
                    }
                    _ => ("unknown_outcome", "turn.unknown"),
                };
                let _ = store.update_turn_scoped(&session_id, &turn_for_task, state, None);
                if let Ok(sequence) =
                    store.append_event(&session_id, Some(&turn_for_task), kind, &response)
                {
                    if let Ok(Some(value)) = store.event(&session_id, sequence) {
                        let _ = event_tx.send(value);
                    }
                }
            }
            Err(error) => {
                let payload = provider_error_payload(&error);
                let _ = store.update_turn_scoped(&session_id, &turn_for_task, "failed", None);
                if let Ok(sequence) =
                    store.append_event(&session_id, Some(&turn_for_task), "turn.failed", &payload)
                {
                    if let Ok(Some(value)) = store.event(&session_id, sequence) {
                        let _ = event_tx.send(value);
                    }
                }
            }
        }
    });
    Ok((StatusCode::ACCEPTED, Json(turn)))
}

#[allow(clippy::too_many_arguments)]
fn spawn_acp_ingestion(
    runtime: ManagedAcpRuntime,
    manager: Arc<AcpManager>,
    identity: SessionIdentity,
    store: Arc<UniversalStore>,
    event_tx: broadcast::Sender<Value>,
    session_id: String,
    native_session_id: String,
    runtime_generation: String,
) {
    let mut events = runtime.events();
    tokio::spawn(async move {
        let mut last_turn_id: Option<String> = None;
        while let Ok(event) = events.recv().await {
            if event["method"] == "acp/disconnected" {
                if manager.runtime_generation(&identity).as_deref().ok()
                    != Some(&runtime_generation)
                {
                    break;
                }
                manager.remove_disconnected(&identity);
                let _ = store.update_session_state(&session_id, "disconnected");
                if let Ok(sequence) = store.append_event(
                    &session_id,
                    None,
                    "session.updated",
                    &json!({"state":"disconnected"}),
                ) {
                    if let Ok(Some(value)) = store.event(&session_id, sequence) {
                        let _ = event_tx.send(value);
                    }
                }
                break;
            }
            if let Some(normalized) = session_events::normalize_acp(&event) {
                if normalized
                    .native_session_id
                    .as_deref()
                    .is_some_and(|value| value != native_session_id)
                {
                    continue;
                }
                let active_turn = store.active_turn(&session_id).ok().flatten();
                if let Some(turn_id) = active_turn.as_ref().and_then(|turn| turn["id"].as_str()) {
                    last_turn_id = Some(turn_id.to_owned());
                }
                let turn_id = active_turn
                    .as_ref()
                    .and_then(|turn| turn["id"].as_str())
                    .or(last_turn_id.as_deref());
                if normalized.kind == "permission.requested" {
                    let request_id = normalized.payload["requestId"].clone();
                    let options = normalized.payload["options"].clone();
                    let Some(turn_id) = turn_id else { continue };
                    let Ok(permission) = store.add_permission(PermissionInput {
                        session_id: &session_id,
                        turn_id,
                        runtime_generation: &runtime_generation,
                        native_request_id: &request_id,
                        options: &options,
                        tool_call: &normalized.payload["toolCall"],
                        expires_at: unix_now().saturating_add(600),
                    }) else {
                        continue;
                    };
                    let mut permission = permission;
                    if let Some(display_name) = manager.display_name(&identity.instance_id) {
                        permission["agent"] = json!(display_name);
                    }
                    if let Ok(sequence) =
                        store.append_event(&session_id, Some(turn_id), normalized.kind, &permission)
                    {
                        if let Ok(Some(value)) = store.event(&session_id, sequence) {
                            let _ = event_tx.send(value);
                        }
                    }
                    continue;
                }
                let message_id = normalized
                    .message_id
                    .unwrap_or_else(|| format!("{}:assistant", turn_id.unwrap_or("session")));
                if normalized.kind == "message.delta" {
                    if let Some(turn_id) = turn_id {
                        if let Some(text) = normalized.payload["text"].as_str() {
                            let _ = store.append_assistant_delta(
                                &session_id,
                                turn_id,
                                &message_id,
                                text,
                            );
                        }
                    }
                }
                if let Ok(sequence) =
                    store.append_event(&session_id, turn_id, normalized.kind, &normalized.payload)
                {
                    if let Ok(Some(value)) = store.event(&session_id, sequence) {
                        let _ = event_tx.send(value);
                    }
                }
            }
        }
    });
}

async fn v2_permissions(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    if state
        .universal
        .session(&id)
        .map_err(|_| ApiError::backend())?
        .is_none()
    {
        return Err(session_not_found());
    }
    Ok(Json(
        json!({"items": state.universal.permissions(&id).map_err(|_| ApiError::backend())?}),
    ))
}

async fn v2_permission_decision(
    State(state): State<AppState>,
    Path((id, permission)): Path<(String, String)>,
    Json(body): Json<V2PermissionDecision>,
) -> Result<Json<Value>, ApiError> {
    let Some((pending_turn_id, generation, _pending_request_id, options, expires_at)) = state
        .universal
        .permission(&id, &permission)
        .map_err(|_| ApiError::backend())?
    else {
        return Err(ApiError::bad_request(
            "permission is stale, unknown, or already resolved",
        ));
    };
    let (provider, instance, native) = state
        .universal
        .session_runtime(&id)
        .map_err(|_| ApiError::backend())?
        .ok_or_else(session_not_found)?;
    let identity = SessionIdentity {
        provider_id: provider,
        instance_id: instance,
        native_session_id: native,
    };
    let runtime = state.acp.runtime(&identity).map_err(|_| ApiError {
        status: StatusCode::SERVICE_UNAVAILABLE,
        message: "managed runtime is unavailable",
        code: Some("AGENT_UNAVAILABLE"),
        retryable: true,
    })?;
    let current_generation = state
        .acp
        .runtime_generation(&identity)
        .map_err(|_| ApiError {
            status: StatusCode::SERVICE_UNAVAILABLE,
            message: "managed runtime generation is unavailable",
            code: Some("AGENT_UNAVAILABLE"),
            retryable: true,
        })?;
    let Some(active) = state
        .universal
        .active_turn(&id)
        .map_err(|_| ApiError::backend())?
    else {
        return Err(ApiError::conflict("permission turn is no longer active"));
    };
    if active["id"] != json!(pending_turn_id)
        || generation != current_generation
        || expires_at < unix_now()
    {
        return Err(ApiError::bad_request(
            "permission runtime generation or expiration does not match",
        ));
    }
    let outcome = if body.cancel {
        json!({"outcome":{"outcome":"cancelled"}})
    } else {
        let Some(option_id) = body.option_id.as_deref() else {
            return Err(ApiError::bad_request("optionId or cancel is required"));
        };
        let offered = options
            .as_array()
            .is_some_and(|values| values.iter().any(|option| option["optionId"] == option_id));
        if !offered {
            return Err(ApiError::bad_request(
                "optionId was not offered by the agent",
            ));
        }
        json!({"outcome":{"outcome":"selected","optionId":option_id}})
    };
    let Some((turn_id, _generation, request_id, _options, _expires_at)) = state
        .universal
        .consume_permission(&id, &permission)
        .map_err(|_| ApiError::backend())?
    else {
        return Err(ApiError::conflict("permission was already resolved"));
    };
    if let Err(error) = runtime.respond(request_id, outcome.clone()).await {
        let _ = state.universal.mark_permission_unknown(&id, &permission);
        let _ = state
            .universal
            .update_turn_scoped(&id, &turn_id, "unknown_outcome", None);
        if let Ok(sequence) = state.universal.append_event(
            &id,
            Some(&turn_id),
            "turn.unknown",
            &json!({"message":error.to_string()}),
        ) {
            publish_universal_event(&state, &id, sequence);
        }
        return Err(ApiError::backend());
    }
    state
        .universal
        .resolve_permission(&id, &permission)
        .map_err(|_| ApiError::backend())?;
    state
        .universal
        .update_turn_scoped(&id, &turn_id, "running", None)
        .map_err(|_| ApiError::backend())?;
    let resolved = json!({"permissionId":permission,"turnId":turn_id,"outcome":outcome["outcome"]});
    let sequence = state
        .universal
        .append_event(
            &id,
            resolved["turnId"].as_str(),
            "permission.resolved",
            &resolved,
        )
        .map_err(|_| ApiError::backend())?;
    publish_universal_event(&state, &id, sequence);
    Ok(Json(resolved))
}

async fn v2_resume_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let session = state
        .universal
        .session(&id)
        .map_err(|_| ApiError::backend())?
        .ok_or_else(session_not_found)?;
    let (provider, instance, native) = state
        .universal
        .session_runtime(&id)
        .map_err(|_| ApiError::backend())?
        .ok_or_else(session_not_found)?;
    if provider == "codex" {
        return Err(ApiError::native_v2_not_supported());
    }
    let workspace = fs::canonicalize(
        session["workspace"]
            .as_str()
            .ok_or_else(ApiError::backend)?,
    )
    .map_err(|_| ApiError::bad_request("stored workspace is unavailable"))?;
    let identity = SessionIdentity {
        provider_id: provider,
        instance_id: instance,
        native_session_id: native.clone(),
    };
    let runtime = match state.acp.resume(&identity, &workspace).await {
        Ok((runtime, true)) => runtime,
        Ok((_, false)) => {
            let mut result = session;
            result["resumed"] = json!(true);
            return Ok(Json(result));
        }
        Err(error) if error.to_string().contains("already in progress") => {
            return Err(ApiError::conflict("session resume is already in progress"));
        }
        Err(error) if error.to_string().contains("unsupported") => {
            return Err(ApiError::resume_unsupported())
        }
        Err(_) => {
            let _ = state.universal.update_session_state(&id, "disconnected");
            return Err(ApiError {
                status: StatusCode::SERVICE_UNAVAILABLE,
                message: "managed runtime could not resume the stored ACP session",
                code: Some("AGENT_UNAVAILABLE"),
                retryable: true,
            });
        }
    };
    let generation = state
        .acp
        .runtime_generation(&identity)
        .map_err(|_| ApiError::backend())?;
    let sequence = state
        .universal
        .append_event(&id, None, "session.updated", &json!({"state":"idle"}))
        .map_err(|_| ApiError::backend())?;
    state
        .universal
        .update_session_state(&id, "idle")
        .map_err(|_| ApiError::backend())?;
    publish_universal_event(&state, &id, sequence);
    spawn_acp_ingestion(
        runtime,
        Arc::clone(&state.acp),
        identity.clone(),
        Arc::clone(&state.universal),
        state.universal_events.clone(),
        id.clone(),
        native,
        generation,
    );
    let mut result = session;
    result["state"] = json!("idle");
    result["resumed"] = json!(true);
    Ok(Json(result))
}

async fn v2_snapshot(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let snapshot = state
        .universal
        .conversation_snapshot(&id, 100)
        .map_err(|_| ApiError::backend())?
        .ok_or_else(session_not_found)?;
    let runtime = state
        .universal
        .session_runtime(&id)
        .map_err(|_| ApiError::backend())?;
    let live_runtime = runtime.as_ref().and_then(|(provider, instance, native)| {
        state
            .acp
            .runtime(&SessionIdentity {
                provider_id: provider.clone(),
                instance_id: instance.clone(),
                native_session_id: native.clone(),
            })
            .ok()
            .filter(ManagedAcpRuntime::is_connected)
    });
    let runtime_available = live_runtime.is_some();
    let capabilities = runtime
        .as_ref()
        .and_then(|(_, instance, _)| state.acp.negotiated_capabilities(instance))
        .unwrap_or(Value::Null);
    let mut snapshot = snapshot;
    snapshot["capabilities"] = capabilities;
    if let Some(runtime) = live_runtime {
        snapshot["capabilities"]["currentModelId"] = json!(runtime.current_model().await);
    }
    snapshot["runtimeAvailable"] = json!(runtime_available);
    if !runtime_available && snapshot["session"]["state"] == "idle" {
        snapshot["session"]["state"] = json!("disconnected");
    }
    Ok(Json(snapshot))
}

async fn v2_close_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let session = state
        .universal
        .session(&id)
        .map_err(|_| ApiError::backend())?
        .ok_or_else(session_not_found)?;
    if session["instanceId"] != "local-daemon" {
        if let Some((provider, instance, native)) = state
            .universal
            .session_runtime(&id)
            .map_err(|_| ApiError::backend())?
        {
            state
                .acp
                .close(&SessionIdentity {
                    provider_id: provider,
                    instance_id: instance,
                    native_session_id: native,
                })
                .await
                .map_err(|_| ApiError {
                    status: StatusCode::SERVICE_UNAVAILABLE,
                    message: "managed runtime shutdown outcome is uncertain",
                    code: Some("AGENT_UNAVAILABLE"),
                    retryable: true,
                })?;
        }
    }
    let sequence = state
        .universal
        .append_event(&id, None, "session.updated", &json!({"state":"closed"}))
        .map_err(|_| ApiError::backend())?;
    publish_universal_event(&state, &id, sequence);
    state
        .universal
        .update_session_state(&id, "closed")
        .map_err(|_| ApiError::backend())?;
    Ok(Json(json!({"closed": true, "id": id})))
}

async fn v2_cancel_turn(
    State(state): State<AppState>,
    Path((id, turn)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let requested = state
        .universal
        .turn(&id, &turn)
        .map_err(|_| ApiError::backend())?
        .ok_or_else(session_not_found)?;
    let Some(active) = state
        .universal
        .active_turn(&id)
        .map_err(|_| ApiError::backend())?
    else {
        return Err(ApiError::conflict("turn is no longer active"));
    };
    if active["id"] != requested["id"] {
        return Err(ApiError::conflict(
            "requested turn is not the active turn for this session",
        ));
    }
    if requested["state"] == "cancelling" {
        return Err(ApiError::conflict(
            "turn cancellation is already in progress",
        ));
    }
    let (provider, instance, native) = state
        .universal
        .session_runtime(&id)
        .map_err(|_| ApiError::backend())?
        .ok_or_else(session_not_found)?;
    if provider == "codex" {
        return Err(ApiError::native_v2_not_supported());
    }
    let runtime = state
        .acp
        .runtime(&SessionIdentity {
            provider_id: provider.clone(),
            instance_id: instance.clone(),
            native_session_id: native.clone(),
        })
        .map_err(|_| ApiError {
            status: StatusCode::SERVICE_UNAVAILABLE,
            message: "managed runtime is unavailable",
            code: Some("AGENT_UNAVAILABLE"),
            retryable: true,
        })?;
    if !state
        .universal
        .transition_turn_to_cancelling(&id, &turn)
        .map_err(|_| ApiError::backend())?
    {
        return Err(ApiError::conflict("turn is no longer cancellable"));
    }
    let sequence = state
        .universal
        .append_event(
            &id,
            Some(&turn),
            "turn.cancelling",
            &json!({"state":"cancelling"}),
        )
        .map_err(|_| ApiError::backend())?;
    publish_universal_event(&state, &id, sequence);
    if let Err(error) = runtime.cancel(&native).await {
        let _ = state
            .universal
            .update_turn_scoped(&id, &turn, "unknown_outcome", None);
        if let Ok(sequence) = state.universal.append_event(
            &id,
            Some(&turn),
            "turn.unknown",
            &json!({"message":error.to_string()}),
        ) {
            publish_universal_event(&state, &id, sequence);
        }
        return Err(ApiError::backend());
    }
    Ok(Json(
        json!({"accepted": true, "state":"cancelling", "turnId": turn}),
    ))
}

async fn v2_events_ws(
    State(state): State<AppState>,
    Path(id): Path<String>,
    axum::extract::Query(query): axum::extract::Query<V2PageQuery>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let session = if let Some(session) = state
        .universal
        .session(&id)
        .map_err(|_| ApiError::backend())?
    {
        session
    } else {
        return Err(session_not_found());
    };
    if session["instanceId"] != "local-daemon" {
        let Some((provider, instance, native)) = state
            .universal
            .session_runtime(&id)
            .map_err(|_| ApiError::backend())?
        else {
            return Err(session_not_found());
        };
        let identity = SessionIdentity {
            provider_id: provider,
            instance_id: instance,
            native_session_id: native,
        };
        if !state
            .acp
            .runtime(&identity)
            .map(|runtime| runtime.is_connected())
            .unwrap_or(false)
        {
            return Err(ApiError {
                status: StatusCode::SERVICE_UNAVAILABLE,
                message: "managed runtime is unavailable; resume the session explicitly",
                code: Some("AGENT_UNAVAILABLE"),
                retryable: true,
            });
        }
    }
    let after = query.after.unwrap_or(0);
    let live = state.universal_events.subscribe();
    let store = Arc::clone(&state.universal);
    let session_id = id.clone();
    Ok(ws.on_upgrade(move |mut socket| async move {
        let mut live = live;
        let high_water = match store.last_event_sequence(&session_id) {
            Ok(value) => value,
            Err(_) => return,
        };
        let mut cursor = after;
        loop {
            let page = match store.events(&session_id, cursor, 500) {
                Ok(value) => value,
                Err(_) => return,
            };
            if page.is_empty() {
                break;
            }
            let page_len = page.len();
            if let Some(first_sequence) = page[0]["sequence"].as_i64() {
                if first_sequence > cursor.saturating_add(1) {
                    let gap = session_events::envelope(
                        &session_id,
                        None,
                        cursor.saturating_add(1),
                        "event.gap",
                        json!({"after":cursor,"availableFrom":first_sequence}),
                        unix_now(),
                    );
                    if socket
                        .send(Message::Text(gap.to_string().into()))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
            }
            for event in page {
                let sequence = event["sequence"].as_i64().unwrap_or(cursor);
                if sequence > high_water {
                    break;
                }
                cursor = sequence;
                if socket
                    .send(Message::Text(event.to_string().into()))
                    .await
                    .is_err()
                {
                    return;
                }
            }
            if cursor >= high_water || page_len < 500 {
                break;
            }
        }
        loop {
            match live.recv().await {
                Ok(event) => {
                    if event["sessionId"] != json!(session_id) {
                        continue;
                    }
                    let sequence = event["sequence"].as_i64().unwrap_or_default();
                    if sequence <= cursor {
                        continue;
                    }
                    // ACP ingestion and prompt completion can publish in a
                    // different order from their SQLite commits. Drain the
                    // journal in sequence order before advancing the cursor.
                    while cursor < sequence {
                        let Ok(page) = store.events(&session_id, cursor, 500) else {
                            return;
                        };
                        if page.is_empty() {
                            return;
                        }
                        for committed in page {
                            let Some(committed_sequence) = committed["sequence"].as_i64() else {
                                return;
                            };
                            if committed_sequence > cursor.saturating_add(1) {
                                let gap = session_events::envelope(
                                    &session_id,
                                    None,
                                    cursor.saturating_add(1),
                                    "event.gap",
                                    json!({"after":cursor,"reload":"snapshot"}),
                                    unix_now(),
                                );
                                let _ = socket.send(Message::Text(gap.to_string().into())).await;
                                return;
                            }
                            if socket
                                .send(Message::Text(committed.to_string().into()))
                                .await
                                .is_err()
                            {
                                return;
                            }
                            cursor = committed_sequence;
                        }
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    let gap = session_events::envelope(
                        &session_id,
                        None,
                        cursor.saturating_add(1),
                        "event.gap",
                        json!({"after":cursor,"reload":"snapshot"}),
                        unix_now(),
                    );
                    let _ = socket.send(Message::Text(gap.to_string().into())).await;
                    break;
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    }))
}

async fn agents(State(state): State<AppState>) -> Json<Value> {
    let mut snapshot = state.agents.snapshot();
    snapshot["runtime"] = state.acp.snapshot();
    Json(snapshot)
}

async fn acp_runtime_status(State(state): State<AppState>) -> Json<Value> {
    Json(state.acp.snapshot())
}

async fn acp_create_session(State(_state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Err(ApiError::legacy_acp_mutation_gone())
}

fn acp_identity(parts: (String, String, String)) -> SessionIdentity {
    SessionIdentity {
        provider_id: parts.0,
        instance_id: parts.1,
        native_session_id: parts.2,
    }
}

async fn acp_prompt(
    State(_state): State<AppState>,
    Path(_parts): Path<(String, String, String)>,
) -> Result<Json<Value>, ApiError> {
    Err(ApiError::legacy_acp_mutation_gone())
}

async fn acp_cancel(
    State(_state): State<AppState>,
    Path(_parts): Path<(String, String, String)>,
) -> Result<Json<Value>, ApiError> {
    Err(ApiError::legacy_acp_mutation_gone())
}

async fn acp_close(
    State(_state): State<AppState>,
    Path(_parts): Path<(String, String, String)>,
) -> Result<Json<Value>, ApiError> {
    Err(ApiError::legacy_acp_mutation_gone())
}

async fn acp_events_ws(
    State(state): State<AppState>,
    Path(parts): Path<(String, String, String)>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let identity = acp_identity(parts);
    let runtime = state
        .acp
        .runtime(&identity)
        .map_err(|_| ApiError::bad_request("exact ACP session identity is not active"))?;
    Ok(ws.on_upgrade(move |mut socket| async move {
        let mut events = runtime.events();
        while let Ok(event) = events.recv().await {
            if socket
                .send(Message::Text(event.to_string().into()))
                .await
                .is_err()
            {
                break;
            }
        }
    }))
}

async fn connections(State(state): State<AppState>) -> Json<Value> {
    let mut snapshot = serde_json::to_value(&state.connections).unwrap_or_else(|_| json!({}));
    let configured_path = std::env::var_os("CODEXPILOT_CONNECTION_CONFIG")
        .map(PathBuf::from)
        .or_else(|| {
            platform::application_paths()
                .ok()
                .map(|paths| paths.config_dir.join("connections.json"))
        });
    if let Some(path) = configured_path {
        if let Ok(config) = connection_setup::load(&path) {
            snapshot["configured"] = Value::Bool(config.is_some());
            snapshot["configuredProvider"] = config
                .as_ref()
                .and_then(|value| {
                    let mut configured = serde_json::to_value(value).ok()?;
                    configured["provider"] = json!(value.provider);
                    configured["bind"] = json!(value.bind);
                    configured["endpoint"] = json!(value.endpoint);
                    configured["tunnelName"] = json!(value.tunnel_name);
                    Some(configured)
                })
                .unwrap_or(Value::Null);
        }
    }
    Json(snapshot)
}

async fn security_headers(request: Request<axum::body::Body>, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    headers.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    headers.insert(
        "content-security-policy",
        HeaderValue::from_static("default-src 'self'; connect-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; base-uri 'none'; frame-ancestors 'none'"),
    );
    response
}

async fn auth_middleware(
    State(state): State<AppState>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let path = request.uri().path();
    let public = matches!(
        path,
        "/auth/state" | "/auth/pair" | "/api/auth/state" | "/api/auth/pair"
    );
    let websocket = request
        .headers()
        .get(header::UPGRADE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case("websocket"));
    let origin_required =
        path.ends_with("/auth/pair") || request.method() != Method::GET || websocket;
    if origin_required
        && !origin_allowed(
            request.headers(),
            request.uri(),
            request.version(),
            &state.auth,
        )
    {
        return ApiError::forbidden().into_response();
    }
    if public {
        return next.run(request).await;
    }
    if !authenticated(request.headers(), &state.auth) {
        return ApiError::unauthorized().into_response();
    }
    next.run(request).await
}

async fn auth_state(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let paired = authenticated_device(&headers, &state.auth).is_some();
    let host_has_devices = state
        .auth
        .config
        .lock()
        .map(|config| !config.devices.is_empty())
        .unwrap_or(false);
    let mut response = Json(json!({
        "paired": paired,
        "hostHasDevices": host_has_devices,
    }))
    .into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, no-cache, must-revalidate"),
    );
    response
}

async fn pair(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<PairRequest>,
) -> Result<Response, ApiError> {
    let key = client_key(&headers);
    if !state.auth.allow_pair(&key) {
        return Err(ApiError {
            status: StatusCode::TOO_MANY_REQUESTS,
            message: "pairing temporarily rate limited",
            code: None,
            retryable: true,
        });
    }
    let mut config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    if config.devices.len() >= DEVICE_LIMIT {
        return Err(ApiError::conflict(
            "device limit reached; revoke an existing device",
        ));
    }
    let Some(challenge) = config.pairing.as_mut() else {
        return Err(ApiError::conflict("no active pairing code is available"));
    };
    if challenge.expires_at < now() || challenge.attempts >= PAIRING_ATTEMPT_LIMIT {
        config.pairing = None;
        save_config(&state.auth.path, &config).map_err(|_| ApiError::backend())?;
        return Err(ApiError::unauthorized());
    }
    if !constant_time_eq(
        &hash_secret(body.code.trim()),
        &hash_secret(&challenge.code),
    ) {
        challenge.attempts += 1;
        if challenge.attempts >= PAIRING_ATTEMPT_LIMIT {
            config.pairing = None;
        }
        record_security_event(&mut config, "pairing_failed", None);
        save_config(&state.auth.path, &config).map_err(|_| ApiError::backend())?;
        return Err(ApiError::unauthorized());
    }
    let token = random_hex(32).map_err(|_| ApiError::backend())?;
    let device_id = random_hex(12).map_err(|_| ApiError::backend())?;
    let device = DeviceRecord {
        id: device_id.clone(),
        name: device_name(body.device_name.as_deref()),
        created_at: now(),
        last_seen: now(),
        token_hash: hash_secret(&token),
    };
    config.devices.push(device);
    config.pairing = None;
    record_security_event(&mut config, "device_paired", Some(&device_id));
    save_config(&state.auth.path, &config).map_err(|_| ApiError::backend())?;
    eprintln!("codexpilot_audit event=device_paired");
    let mut response = Json(json!({"paired": true})).into_response();
    set_auth_cookie(
        response.headers_mut(),
        &state.auth.cookie_name,
        &token,
        state.auth.secure_cookie,
    );
    Ok(response)
}

async fn revoke(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, ApiError> {
    let device_id =
        authenticated_device(&headers, &state.auth).ok_or_else(ApiError::unauthorized)?;
    let mut config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    config.devices.retain(|device| device.id != device_id);
    config
        .push_subscriptions
        .retain(|subscription| subscription.device_id != device_id);
    config.push_preferences.remove(&device_id);
    config.pairing = Some(new_pairing_challenge().map_err(|_| ApiError::backend())?);
    record_security_event(&mut config, "device_revoked", Some(&device_id));
    save_config(&state.auth.path, &config).map_err(|_| ApiError::backend())?;
    eprintln!("codexpilot_audit event=device_revoked");
    let mut response = Json(json!({"paired": false})).into_response();
    clear_auth_cookie(
        response.headers_mut(),
        &state.auth.cookie_name,
        state.auth.secure_cookie,
    );
    Ok(response)
}

async fn devices(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let current = authenticated_device(&headers, &state.auth).ok_or_else(ApiError::unauthorized)?;
    let config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    let devices = config
        .devices
        .iter()
        .map(|device| PublicDevice {
            id: device.id.clone(),
            name: device.name.clone(),
            created_at: device.created_at,
            last_seen: device.last_seen,
            current: device.id == current,
        })
        .collect::<Vec<_>>();
    Ok(Json(json!({"devices": devices, "limit": DEVICE_LIMIT})))
}

async fn rename_device(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<DeviceNameRequest>,
) -> Result<Json<Value>, ApiError> {
    let current = authenticated_device(&headers, &state.auth).ok_or_else(ApiError::unauthorized)?;
    let mut config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    let device = config
        .devices
        .iter_mut()
        .find(|device| device.id == id)
        .ok_or_else(|| ApiError::bad_request("device is unavailable"))?;
    device.name = device_name(body.name.as_deref());
    record_security_event(&mut config, "device_renamed", Some(&id));
    save_config(&state.auth.path, &config).map_err(|_| ApiError::backend())?;
    Ok(Json(json!({"ok": true, "current": current == id})))
}

async fn revoke_device(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let current = authenticated_device(&headers, &state.auth).ok_or_else(ApiError::unauthorized)?;
    let mut config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    let before = config.devices.len();
    config.devices.retain(|device| device.id != id);
    if before == config.devices.len() {
        return Err(ApiError::bad_request("device is unavailable"));
    }
    config
        .push_subscriptions
        .retain(|subscription| subscription.device_id != id);
    config.push_preferences.remove(&id);
    if config.devices.is_empty() {
        config.pairing = Some(new_pairing_challenge().map_err(|_| ApiError::backend())?);
    }
    record_security_event(&mut config, "device_revoked", Some(&id));
    save_config(&state.auth.path, &config).map_err(|_| ApiError::backend())?;
    let mut response = Json(json!({"revoked": true, "current": current == id})).into_response();
    if current == id {
        clear_auth_cookie(
            response.headers_mut(),
            &state.auth.cookie_name,
            state.auth.secure_cookie,
        );
    }
    Ok(response)
}

async fn revoke_other_devices(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let current = authenticated_device(&headers, &state.auth).ok_or_else(ApiError::unauthorized)?;
    let mut config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    config.devices.retain(|device| device.id == current);
    config
        .push_subscriptions
        .retain(|subscription| subscription.device_id == current);
    record_security_event(&mut config, "devices_revoked_other", Some(&current));
    save_config(&state.auth.path, &config).map_err(|_| ApiError::backend())?;
    Ok(Json(json!({"revoked": true, "currentDeviceId": current})))
}

async fn revoke_all_devices(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let current = authenticated_device(&headers, &state.auth).ok_or_else(ApiError::unauthorized)?;
    let mut config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    config.devices.clear();
    config.push_subscriptions.clear();
    config.push_preferences.clear();
    config.pairing = Some(new_pairing_challenge().map_err(|_| ApiError::backend())?);
    record_security_event(&mut config, "devices_revoked_all", Some(&current));
    save_config(&state.auth.path, &config).map_err(|_| ApiError::backend())?;
    let mut response = Json(json!({"paired": false})).into_response();
    clear_auth_cookie(
        response.headers_mut(),
        &state.auth.cookie_name,
        state.auth.secure_cookie,
    );
    Ok(response)
}

async fn create_pairing(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<DeviceNameRequest>,
) -> Result<Json<Value>, ApiError> {
    let current = authenticated_device(&headers, &state.auth).ok_or_else(ApiError::unauthorized)?;
    let mut config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    if config.devices.len() >= DEVICE_LIMIT {
        return Err(ApiError::conflict(
            "device limit reached; revoke an existing device",
        ));
    }
    let challenge = new_pairing_challenge().map_err(|_| ApiError::backend())?;
    let code = challenge.code.clone();
    let expires_at = challenge.expires_at;
    config.pairing = Some(challenge);
    record_security_event(&mut config, "pairing_code_created", Some(&current));
    save_config(&state.auth.path, &config).map_err(|_| ApiError::backend())?;
    let _ = body;
    Ok(Json(json!({"pairingCode": code, "expiresAt": expires_at})))
}

async fn security_events(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    authenticated_device(&headers, &state.auth).ok_or_else(ApiError::unauthorized)?;
    let config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    Ok(Json(
        json!({"events": config.security_events.iter().rev().take(100).collect::<Vec<_>>()}),
    ))
}

async fn register_push(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<PushSubscriptionRequest>,
) -> Result<Json<Value>, ApiError> {
    let device_id =
        authenticated_device(&headers, &state.auth).ok_or_else(ApiError::unauthorized)?;
    if !push_endpoint_allowed(&body.endpoint) || body.endpoint.len() > 2048 {
        return Err(ApiError::bad_request("push endpoint is not supported"));
    }
    let keys = body
        .keys
        .filter(valid_push_keys)
        .ok_or_else(|| ApiError::bad_request("push subscription keys are invalid"))?;
    let mut config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    config.push_subscriptions.retain(|subscription| {
        subscription.device_id != device_id || subscription.endpoint == body.endpoint
    });
    config.push_subscriptions.push(PushSubscription {
        device_id: device_id.clone(),
        endpoint: body.endpoint,
        keys: Some(keys),
        created_at: now(),
        last_seen: now(),
        last_attempt: None,
        last_outcome: None,
        last_detail: None,
        delivered_events: Vec::new(),
    });
    config
        .push_preferences
        .entry(device_id.clone())
        .or_insert_with(PushPreferences::default);
    config.push_subscriptions.truncate(DEVICE_LIMIT * 4);
    record_security_event(&mut config, "push_subscription_added", Some(&device_id));
    save_config(&state.auth.path, &config).map_err(|_| ApiError::backend())?;
    Ok(Json(
        json!({"stored": true, "delivery": "experimental", "backgroundDelivery": "not verified"}),
    ))
}

async fn remove_push(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<PushSubscriptionRequest>,
) -> Result<Json<Value>, ApiError> {
    let device_id =
        authenticated_device(&headers, &state.auth).ok_or_else(ApiError::unauthorized)?;
    let mut config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    config.push_subscriptions.retain(|subscription| {
        !(subscription.device_id == device_id && subscription.endpoint == body.endpoint)
    });
    record_security_event(&mut config, "push_subscription_removed", Some(&device_id));
    save_config(&state.auth.path, &config).map_err(|_| ApiError::backend())?;
    Ok(Json(json!({"removed": true})))
}

#[derive(Clone)]
struct PushNotification {
    id: String,
    kind: &'static str,
    payload: Vec<u8>,
    topic: String,
}

fn push_notification(event: &Value) -> Option<PushNotification> {
    let method = event.get("method")?.as_str()?;
    let params = event.get("params").unwrap_or(&Value::Null);
    let (kind, identity) = match method {
        "turn/completed" | "turn/failed" => {
            let thread = params.get("threadId").and_then(Value::as_str).or_else(|| {
                params
                    .get("turn")
                    .and_then(|turn| turn.get("threadId"))
                    .and_then(Value::as_str)
            })?;
            let turn = params.get("turnId").and_then(Value::as_str).or_else(|| {
                params
                    .get("turn")
                    .and_then(|turn| turn.get("id"))
                    .and_then(Value::as_str)
            })?;
            (
                if method == "turn/completed" {
                    "completed"
                } else {
                    "failed"
                },
                format!("{thread}:{turn}"),
            )
        }
        "pilot/approval/request" => {
            let request_id = params.get("requestId")?;
            ("approval", serde_json::to_string(request_id).ok()?)
        }
        "thread/goal/updated" => {
            let status = params
                .get("goal")
                .and_then(|goal| goal.get("status"))
                .and_then(Value::as_str)?;
            if status != "complete" {
                return None;
            }
            (
                "goal",
                format!(
                    "{}:{}",
                    params.get("threadId")?.as_str()?,
                    params.get("turnId").unwrap_or(&Value::Null)
                ),
            )
        }
        _ => return None,
    };
    let id = format!("{method}:{identity}");
    Some(PushNotification {
        topic: push::topic_for(&id),
        payload: serde_json::to_vec(&json!({"kind": kind})).ok()?,
        id,
        kind,
    })
}

async fn dispatch_push(
    push: Arc<PushSender>,
    auth: Arc<AuthState>,
    notification: PushNotification,
) {
    if !push.claim_event(&notification.id) {
        return;
    }
    let candidates = {
        let Ok(config) = auth.config.lock() else {
            return;
        };
        config
            .push_subscriptions
            .iter()
            .filter(|subscription| {
                let preferences = config
                    .push_preferences
                    .get(&subscription.device_id)
                    .cloned()
                    .unwrap_or_default();
                preferences.enabled
                    && match notification.kind {
                        "completed" => preferences.completed,
                        "failed" => preferences.failed,
                        "approval" => preferences.approval,
                        "goal" => preferences.goal,
                        _ => false,
                    }
                    && !subscription.delivered_events.contains(&notification.id)
                    && subscription.keys.is_some()
            })
            .cloned()
            .collect::<Vec<_>>()
    };
    for subscription in candidates {
        let Some(keys) = subscription.keys.clone() else {
            continue;
        };
        let data = PushSubscriptionData {
            endpoint: subscription.endpoint.clone(),
            keys,
        };
        let outcome = push
            .send(&data, &notification.payload, &notification.topic)
            .await;
        let Ok(mut config) = auth.config.lock() else {
            continue;
        };
        if outcome.status == "expired" {
            config.push_subscriptions.retain(|current| {
                !(current.device_id == subscription.device_id
                    && current.endpoint == subscription.endpoint)
            });
        } else if let Some(current) = config.push_subscriptions.iter_mut().find(|current| {
            current.device_id == subscription.device_id && current.endpoint == subscription.endpoint
        }) {
            current.last_attempt = Some(now());
            current.last_outcome = Some(outcome.status.clone());
            current.last_detail = outcome.detail.clone();
            if outcome.status == "submitted" {
                current.delivered_events.push(notification.id.clone());
                if current.delivered_events.len() > 64 {
                    let remove = current.delivered_events.len() - 64;
                    current.delivered_events.drain(0..remove);
                }
            }
        }
        let _ = save_config(&auth.path, &config);
    }
}

async fn push_status(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let device_id =
        authenticated_device(&headers, &state.auth).ok_or_else(ApiError::unauthorized)?;
    let config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    let subscription = config
        .push_subscriptions
        .iter()
        .filter(|subscription| subscription.device_id == device_id)
        .max_by_key(|subscription| subscription.last_seen)
        .map(|subscription| {
            json!({
                "subscribed": true,
                "lastAttempt": subscription.last_attempt,
                "lastOutcome": subscription.last_outcome,
                "lastDetail": subscription.last_detail,
            })
        })
        .unwrap_or_else(|| json!({"subscribed": false}));
    let preferences = config
        .push_preferences
        .get(&device_id)
        .cloned()
        .unwrap_or_default();
    Ok(Json(json!({
        "supported": true,
        "secureOrigin": state.auth.secure_cookie,
        "vapid": {
            "configured": state.push.vapid().configured(),
            "subjectConfigured": state.push.vapid().subject_configured(),
            "publicKey": state.push.vapid().public_key(),
        },
        "subscription": subscription,
        "preferences": preferences,
    })))
}

async fn push_preferences(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let device_id =
        authenticated_device(&headers, &state.auth).ok_or_else(ApiError::unauthorized)?;
    let config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    Ok(Json(json!({
        "preferences": config.push_preferences.get(&device_id).cloned().unwrap_or_default()
    })))
}

async fn update_push_preferences(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<PushPreferencesRequest>,
) -> Result<Json<Value>, ApiError> {
    let device_id =
        authenticated_device(&headers, &state.auth).ok_or_else(ApiError::unauthorized)?;
    let mut config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    let preferences = PushPreferences {
        enabled: body.enabled,
        completed: body.completed,
        failed: body.failed,
        approval: body.approval,
        goal: body.goal,
        usage: body.usage,
    };
    config
        .push_preferences
        .insert(device_id, preferences.clone());
    save_config(&state.auth.path, &config).map_err(|_| ApiError::backend())?;
    Ok(Json(json!({"preferences": preferences})))
}

async fn test_push(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let device_id =
        authenticated_device(&headers, &state.auth).ok_or_else(ApiError::unauthorized)?;
    let subscription = {
        let config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
        config
            .push_subscriptions
            .iter()
            .filter(|subscription| subscription.device_id == device_id)
            .max_by_key(|subscription| subscription.last_seen)
            .cloned()
            .ok_or_else(|| ApiError::conflict("this device has no active push subscription"))?
    };
    let keys = subscription
        .keys
        .clone()
        .ok_or_else(|| ApiError::bad_request("push subscription keys are unavailable"))?;
    let data = PushSubscriptionData {
        endpoint: subscription.endpoint.clone(),
        keys,
    };
    let outcome = state
        .push
        .send(
            &data,
            br#"{"kind":"test"}"#,
            &push::topic_for(&format!("test:{}", now())),
        )
        .await;
    let Ok(mut config) = state.auth.config.lock() else {
        return Err(ApiError::backend());
    };
    if let Some(current) = config
        .push_subscriptions
        .iter_mut()
        .find(|current| current.device_id == device_id && current.endpoint == subscription.endpoint)
    {
        current.last_attempt = Some(now());
        current.last_outcome = Some(outcome.status.clone());
        current.last_detail = outcome.detail.clone();
    }
    save_config(&state.auth.path, &config).map_err(|_| ApiError::backend())?;
    Ok(Json(json!({"outcome": outcome})))
}

async fn host_info(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    authenticated_device(&headers, &state.auth).ok_or_else(ApiError::unauthorized)?;
    let config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    Ok(Json(
        json!({"hostId": config.host_id, "hostName": config.host_name.clone().or_else(|| std::env::var("CODEXPILOT_HOST_NAME").ok()).unwrap_or_else(|| "This workstation".to_owned()), "applicationVersion": env!("CARGO_PKG_VERSION"), "codexProtocolVersion": CODEX_PROTOCOL_VERSION, "secureOrigin": state.auth.secure_cookie}),
    ))
}

async fn rename_host(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<HostNameRequest>,
) -> Result<Json<Value>, ApiError> {
    authenticated_device(&headers, &state.auth).ok_or_else(ApiError::unauthorized)?;
    if body.name.trim().is_empty() || body.name.len() > 80 {
        return Err(ApiError::bad_request("host name is invalid"));
    }
    let mut config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    config.host_name = Some(body.name.trim().to_owned());
    record_security_event(&mut config, "host_renamed", None);
    save_config(&state.auth.path, &config).map_err(|_| ApiError::backend())?;
    Ok(Json(json!({"ok": true})))
}

async fn sessions(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    let sessions = client.sessions().await.map_err(|error| {
        eprintln!("codexpilot_audit event=sessions_error kind={error:#}");
        ApiError::backend()
    })?;
    state
        .telemetry
        .record_sessions(&sessions)
        .map_err(|_| ApiError::backend())?;
    Ok(Json(sessions))
}

async fn models(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    client
        .model_list()
        .await
        .map(Json)
        .map_err(|_| ApiError::backend())
}

async fn usage(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    let thread = query.get("thread").map(String::as_str);
    let usage = client
        .account_usage(thread)
        .await
        .map_err(|_| ApiError::backend())?;
    let rates = client
        .account_rate_limits()
        .await
        .map_err(|_| ApiError::backend())?;
    let account_id =
        if let Ok(response) = serde_json::from_value::<RateLimitResponse>(rates.clone()) {
            let account_id = response.account_id.clone();
            let _ = state.telemetry.record_rate_limits(&response);
            account_id
        } else {
            None
        };
    let _ = state
        .telemetry
        .record_native_usage(account_id.as_deref(), &usage);
    Ok(Json(json!({"usage": usage, "rateLimits": rates})))
}

#[derive(Debug, Deserialize)]
struct TelemetryQuery {
    from: Option<i64>,
    to: Option<i64>,
}

async fn telemetry(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<TelemetryQuery>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    let to = query.to.unwrap_or_else(unix_now);
    let from = query.from.unwrap_or(to.saturating_sub(7 * 24 * 60 * 60));
    if from < 0 || to <= from || to.saturating_sub(from) > 366 * 24 * 60 * 60 {
        return Err(ApiError::bad_request(
            "telemetry range must be positive and at most 366 days",
        ));
    }
    let usage = client
        .account_usage(None)
        .await
        .map_err(|_| ApiError::backend())?;
    let rates = client
        .account_rate_limits()
        .await
        .map_err(|_| ApiError::backend())?;
    let account_id = rates.get("accountId").and_then(Value::as_str);
    if let Ok(response) = serde_json::from_value::<RateLimitResponse>(rates.clone()) {
        state
            .telemetry
            .record_rate_limits(&response)
            .map_err(|_| ApiError::backend())?;
    }
    state
        .telemetry
        .record_native_usage(account_id, &usage)
        .map_err(|_| ApiError::backend())?;
    let sessions = client.sessions().await.map_err(|_| ApiError::backend())?;
    state
        .telemetry
        .record_sessions(&sessions)
        .map_err(|_| ApiError::backend())?;
    let analytics = state
        .telemetry
        .overview(from, to)
        .map_err(|_| ApiError::backend())?;
    Ok(Json(json!({
        "protocolVersion": CODEX_PROTOCOL_VERSION,
        "collectedAt": unix_now(),
        "native": {"usage": usage, "rateLimits": rates},
        "analytics": analytics,
        "host": host_snapshot(&state, &sessions),
    })))
}

async fn productivity_prompts(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<ProductivityQuery>,
) -> Result<Json<Value>, ApiError> {
    state
        .productivity
        .list_prompts(query.q.as_deref())
        .map(Json)
        .map_err(|_| ApiError::backend())
}

async fn productivity_prompt_create(
    State(state): State<AppState>,
    Json(input): Json<PromptInput>,
) -> Result<Json<Value>, ApiError> {
    state
        .productivity
        .save_prompt(None, &input)
        .map(Json)
        .map_err(|_| ApiError::bad_request("prompt is invalid"))
}

async fn productivity_prompt_update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<PromptInput>,
) -> Result<Json<Value>, ApiError> {
    state
        .productivity
        .save_prompt(Some(&id), &input)
        .map(Json)
        .map_err(|_| ApiError::bad_request("prompt is invalid or read-only"))
}

async fn productivity_prompt_delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    state
        .productivity
        .delete_prompt(&id)
        .map_err(|_| ApiError::bad_request("prompt is unavailable or read-only"))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn productivity_prompt_duplicate(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state
        .productivity
        .duplicate_prompt(&id)
        .map(Json)
        .map_err(|_| ApiError::bad_request("prompt is unavailable"))
}

async fn productivity_prompt_use(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    state
        .productivity
        .mark_prompt_used(&id)
        .map_err(|_| ApiError::bad_request("prompt is unavailable"))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn productivity_workflows(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    state
        .productivity
        .list_workflows()
        .map(Json)
        .map_err(|_| ApiError::backend())
}

async fn productivity_workflow_create(
    State(state): State<AppState>,
    Json(input): Json<WorkflowInput>,
) -> Result<Json<Value>, ApiError> {
    state
        .productivity
        .save_workflow(None, &input)
        .map(Json)
        .map_err(|_| ApiError::bad_request("workflow is invalid"))
}

async fn productivity_workflow_update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<WorkflowInput>,
) -> Result<Json<Value>, ApiError> {
    state
        .productivity
        .save_workflow(Some(&id), &input)
        .map(Json)
        .map_err(|_| ApiError::bad_request("workflow is invalid or read-only"))
}

async fn productivity_workflow_duplicate(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state
        .productivity
        .duplicate_workflow(&id)
        .map(Json)
        .map_err(|_| ApiError::bad_request("workflow is unavailable"))
}

async fn productivity_execution_start(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<WorkflowExecutionRequest>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    let Some(thread_id) = input.thread_id.as_deref() else {
        return Err(ApiError::bad_request(
            "workflow execution requires an exact loaded thread",
        ));
    };
    let loaded = client
        .loaded()
        .await
        .map_err(|_| ApiError::bad_request("workflow thread could not be verified"))?;
    if !loaded.contains(thread_id) {
        return Err(ApiError::bad_request(
            "workflow thread is not loaded; refusing cross-thread binding",
        ));
    }
    if let Some(workspace) = input.workspace.as_deref() {
        let thread = client
            .read(thread_id)
            .await
            .map_err(|_| ApiError::bad_request("workflow thread could not be read"))?;
        if thread["cwd"].as_str() != Some(workspace) {
            return Err(ApiError::bad_request(
                "workflow workspace does not match the exact thread",
            ));
        }
    }
    state
        .productivity
        .start_execution(&id, Some(thread_id), input.workspace.as_deref())
        .map(Json)
        .map_err(|_| ApiError::bad_request("workflow execution cannot be started"))
}

async fn productivity_executions(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    state
        .productivity
        .list_executions()
        .map(Json)
        .map_err(|_| ApiError::backend())
}

async fn productivity_execution_update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<WorkflowExecutionUpdate>,
) -> Result<Json<Value>, ApiError> {
    if input.current_step < 0 || input.current_step > 1000 {
        return Err(ApiError::bad_request("workflow step is invalid"));
    }
    state
        .productivity
        .advance_execution(
            &id,
            &input.status,
            input.current_step,
            input.note.as_deref(),
        )
        .map(Json)
        .map_err(|_| ApiError::bad_request("workflow execution transition is invalid"))
}

async fn productivity_execution_step_execute(
    State(state): State<AppState>,
    Path((execution_id, step)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    let step = step
        .parse::<i64>()
        .map_err(|_| ApiError::bad_request("workflow step is invalid"))?;
    let prepared = state
        .productivity
        .begin_step(&execution_id, step)
        .map_err(|_| ApiError::bad_request("workflow step is not ready"))?;
    let thread_id = prepared["threadId"]
        .as_str()
        .ok_or_else(|| ApiError::bad_request("workflow execution has no thread"))?;
    let instructions = prepared["instructions"].as_str().unwrap_or_default();
    let turn = match client.start_turn(thread_id, instructions).await {
        Ok(turn) => turn,
        Err(_) => {
            let _ = state.productivity.mark_execution_uncertain(
                &execution_id,
                step,
                "native task result is uncertain; reconcile the exact session before continuing",
            );
            return Err(ApiError::bad_request("workflow step result is uncertain"));
        }
    };
    let Some(turn_id) = turn["turn"]["id"].as_str() else {
        let _ = state.productivity.mark_execution_uncertain(
            &execution_id,
            step,
            "native turn started but the response contained no exact turn identity",
        );
        return Err(ApiError::bad_request(
            "native response had no turn identity",
        ));
    };
    if state
        .productivity
        .bind_step_turn(&execution_id, step, turn_id)
        .is_err()
    {
        let _ = state.productivity.mark_execution_uncertain(
            &execution_id,
            step,
            "native turn started but local workflow ownership could not be persisted",
        );
        return Err(ApiError::bad_request("workflow ownership is uncertain"));
    }
    Ok(Json(
        json!({"executionId": execution_id, "step": step, "turnId": turn_id, "threadId": thread_id, "status": "running"}),
    ))
}

async fn productivity_execution_step_update(
    State(state): State<AppState>,
    Path((execution_id, step)): Path<(String, String)>,
    Json(input): Json<WorkflowStepUpdate>,
) -> Result<Json<Value>, ApiError> {
    let step = step
        .parse::<i64>()
        .map_err(|_| ApiError::bad_request("workflow step is invalid"))?;
    state
        .productivity
        .update_step(&execution_id, step, &input.status, input.note.as_deref())
        .map(Json)
        .map_err(|_| ApiError::bad_request("workflow checkpoint transition is invalid"))
}

async fn productivity_preferences(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    state
        .productivity
        .preferences()
        .map(Json)
        .map_err(|_| ApiError::backend())
}

async fn productivity_preference_set(
    State(state): State<AppState>,
    Path(path): Path<PreferencePath>,
    Json(input): Json<PreferenceRequest>,
) -> Result<StatusCode, ApiError> {
    state
        .productivity
        .set_pin(&path.kind, &path.value, input.pinned)
        .map_err(|_| ApiError::bad_request("preference is invalid"))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn productivity_preference_delete(
    State(state): State<AppState>,
    Path(path): Path<PreferencePath>,
) -> Result<StatusCode, ApiError> {
    state
        .productivity
        .set_pin(&path.kind, &path.value, false)
        .map_err(|_| ApiError::bad_request("preference is invalid"))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn productivity_search(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<ProductivityQuery>,
) -> Result<Json<Value>, ApiError> {
    let query = query.q.unwrap_or_default();
    if query.len() > 128 {
        return Err(ApiError::bad_request("search query is too long"));
    }
    let mut results = state
        .productivity
        .search(&query)
        .map_err(|_| ApiError::backend())?
        .as_array()
        .cloned()
        .unwrap_or_default();
    let needle = query.to_lowercase();
    if let Some(client) = state.client.connected() {
        if let Ok(sessions) = client.sessions().await {
            for (cwd, entries) in sessions["workspaces"].as_object().into_iter().flatten() {
                for entry in entries.as_array().into_iter().flatten() {
                    let title = entry["thread"]["name"]
                        .as_str()
                        .or_else(|| entry["thread"]["title"].as_str())
                        .unwrap_or("Codex session");
                    if format!("{title} {cwd}").to_lowercase().contains(&needle) {
                        results.push(json!({"kind":"session","id":entry["thread"]["id"],"label":title,"detail":cwd}));
                    }
                    if results.len() >= 40 {
                        break;
                    }
                }
                if results.len() >= 40 {
                    break;
                }
            }
        }
    }
    for command in commands::registry() {
        if format!("{} {}", command.name, command.description)
            .to_lowercase()
            .contains(&needle)
        {
            results.push(json!({"kind":"command","id":command.name,"label":format!("/{}", command.name),"detail":command.description}));
        }
    }
    results.truncate(50);
    Ok(Json(Value::Array(results)))
}

async fn productivity_agents(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<ProductivityQuery>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    if query
        .thread
        .as_deref()
        .is_some_and(|thread| thread.len() > 256)
    {
        return Err(ApiError::bad_request("thread identity is invalid"));
    }
    let Some(thread_id) = query.thread.as_deref() else {
        return Err(ApiError::bad_request("a session is required"));
    };
    let thread = client
        .read(thread_id)
        .await
        .map_err(|_| ApiError::bad_request("session is unavailable"))?;
    let mut agents = Vec::new();
    if thread["agentThreadId"].as_str().is_some()
        || thread["parentThreadId"].as_str().is_some()
        || thread["attachedToThreadId"].as_str().is_some()
    {
        agents.push(json!({
            "threadId": thread["id"],
            "parentThreadId": thread["parentThreadId"].as_str().or_else(|| thread["attachedToThreadId"].as_str()),
            "agentThreadId": thread["agentThreadId"],
            "agentNickname": thread["agentNickname"],
            "agentRole": thread["agentRole"],
            "source": "thread metadata"
        }));
    }
    let history = client
        .history(thread_id)
        .await
        .map_err(|_| ApiError::backend())?;
    for turn in history.iter().take(50) {
        let items = turn["turn"]["items"]
            .as_array()
            .or_else(|| turn["items"].as_array())
            .into_iter()
            .flatten();
        for item in items {
            match item["type"].as_str() {
                Some("subAgentActivity") => agents.push(json!({
                    "type": "subAgentActivity",
                    "id": item["id"],
                    "kind": item["kind"],
                    "agentThreadId": item["agentThreadId"],
                    "agentPath": item["agentPath"],
                    "model": item["model"],
                    "reasoningEffort": item["reasoningEffort"]
                })),
                Some("collabAgentToolCall") => agents.push(json!({
                    "type": "collabAgentToolCall",
                    "id": item["id"],
                    "tool": item["tool"],
                    "status": item["status"],
                    "senderThreadId": item["senderThreadId"],
                    "receiverThreadIds": item["receiverThreadIds"],
                    "agentsStates": item["agentsStates"],
                    "model": item["model"],
                    "reasoningEffort": item["reasoningEffort"]
                })),
                _ => {}
            }
        }
    }
    Ok(Json(json!({
        "supported": true,
        "schema": "Codex 0.173.0 Thread metadata, subAgentActivity and collabAgentToolCall",
        "agents": agents,
        "controls": {"supported": false, "reason": "Agent actions are read-only until native ownership semantics are verified"}
    })))
}

async fn productivity_github(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<ProductivityQuery>,
) -> Result<Json<Value>, ApiError> {
    let Some(thread) = query.thread.as_deref() else {
        return Err(ApiError::bad_request("a session is required"));
    };
    let root = workspace_path(&state, thread, ".").await?;
    let remote = git_output(&root, &["remote", "get-url", "origin"])
        .await
        .ok();
    let Some(remote) = remote.and_then(|remote| parse_github_remote(remote.trim())) else {
        return Ok(Json(
            json!({"available": false, "reason": "workspace has no verified GitHub origin"}),
        ));
    };
    let branch = git_output(&root, &["branch", "--show-current"])
        .await
        .unwrap_or_default()
        .trim()
        .to_owned();
    let status = git_output(
        &root,
        &[
            "status",
            "--porcelain=v1",
            "--branch",
            "--untracked-files=no",
            "--",
            ".",
        ],
    )
    .await
    .unwrap_or_default();
    let repository = remote["fullName"].as_str().unwrap_or_default();
    let github_cli = command_available("gh");
    let pull_requests = if github_cli {
        gh_json(
            &[
                "pr",
                "list",
                "--repo",
                repository,
                "--limit",
                "20",
                "--json",
                "number,title,state,isDraft,url,reviewDecision,statusCheckRollup,updatedAt",
            ],
            256 * 1024,
        )
        .await
    } else {
        None
    };
    let checks = if github_cli {
        gh_json(
            &[
                "run",
                "list",
                "--repo",
                repository,
                "--limit",
                "20",
                "--json",
                "databaseId,name,status,conclusion,workflowName,url,createdAt,updatedAt,headBranch",
            ],
            256 * 1024,
        )
        .await
    } else {
        None
    };
    let issues = if github_cli {
        gh_json(
            &[
                "issue",
                "list",
                "--repo",
                repository,
                "--limit",
                "20",
                "--json",
                "number,title,state,url,updatedAt,labels",
            ],
            128 * 1024,
        )
        .await
    } else {
        None
    };
    let release = if github_cli {
        gh_json(
            &[
                "release",
                "view",
                "--repo",
                repository,
                "--json",
                "tagName,name,isDraft,isPrerelease,publishedAt,url",
            ],
            64 * 1024,
        )
        .await
    } else {
        None
    };
    Ok(Json(json!({
        "available": true,
        "repository": remote,
        "branch": branch,
        "status": status,
        "githubCli": github_cli,
        "pullRequests": pull_requests.unwrap_or_else(|| json!([])),
        "checks": checks.unwrap_or_else(|| json!([])),
        "issues": issues.unwrap_or_else(|| json!([])),
        "release": release.unwrap_or(Value::Null),
        "readOnly": true,
        "message": if github_cli { "Repository, pull request, issue and CI metadata was read through the authenticated local GitHub CLI. No mutation command is exposed." } else { "Repository metadata is available. Pull requests and CI require an authenticated local GitHub CLI." }
    })))
}

async fn gh_json(args: &[&str], max_bytes: usize) -> Option<Value> {
    let mut command = Command::new("/usr/bin/gh");
    let output = timeout(
        Duration::from_secs(8),
        command
            .args(args)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_PAGER", "cat")
            .kill_on_drop(true)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() || output.stdout.len() > max_bytes {
        return None;
    }
    serde_json::from_slice(&output.stdout).ok()
}

fn command_available(command: &str) -> bool {
    std::process::Command::new(command)
        .arg("--version")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

fn parse_github_remote(remote: &str) -> Option<Value> {
    let normalized = remote.strip_suffix(".git").unwrap_or(remote);
    let path = normalized
        .strip_prefix("https://github.com/")
        .or_else(|| normalized.strip_prefix("http://github.com/"))
        .or_else(|| normalized.strip_prefix("git@github.com:"))?;
    let mut parts = path.split('/');
    let owner = parts.next()?;
    let name = parts.next()?;
    if parts.next().is_some()
        || owner.is_empty()
        || name.is_empty()
        || !owner
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
    {
        return None;
    }
    Some(
        json!({"owner": owner, "name": name, "fullName": format!("{owner}/{name}"), "url": format!("https://github.com/{owner}/{name}")}),
    )
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

fn publish_universal_event(state: &AppState, session_id: &str, sequence: i64) {
    if let Ok(Some(event)) = state.universal.event(session_id, sequence) {
        let _ = state.universal_events.send(event);
    }
}

fn host_snapshot(state: &AppState, sessions: &Value) -> Value {
    let session_count = sessions
        .get("workspaces")
        .and_then(Value::as_object)
        .map(|workspaces| {
            workspaces
                .values()
                .filter_map(Value::as_array)
                .map(Vec::len)
                .sum::<usize>()
        })
        .unwrap_or(0);
    let uptime_seconds = fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|value| value.split_whitespace().next()?.parse::<f64>().ok());
    let load_average_1m = fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|value| value.split_whitespace().next()?.parse::<f64>().ok());
    let memory = fs::read_to_string("/proc/meminfo").ok().map(|contents| {
        let values = contents
            .lines()
            .filter_map(|line| {
                let (key, value) = line.split_once(':')?;
                let amount = value.split_whitespace().next()?.parse::<u64>().ok()?;
                Some((key.to_owned(), amount * 1024))
            })
            .collect::<HashMap<_, _>>();
        json!({"totalBytes": values.get("MemTotal"), "availableBytes": values.get("MemAvailable")})
    });
    json!({
        "application": "running",
        "applicationVersion": env!("CARGO_PKG_VERSION"),
        "codexProtocolVersion": CODEX_PROTOCOL_VERSION,
        "codexDaemonConnected": state.client.is_connected(),
        "activeSessions": session_count,
        "uptimeSeconds": uptime_seconds,
        "loadAverage1m": load_average_1m,
        "memory": memory,
        "disk": {"status": "unavailable", "reason": "No portable unprivileged disk sampler is enabled"},
        "telemetryStorageBytes": fs::metadata(state.telemetry.path()).map(|metadata| metadata.len()).unwrap_or(0),
    })
}

async fn skills(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    let thread = query
        .get("thread")
        .ok_or_else(|| ApiError::bad_request("thread is required"))?;
    let session = client
        .read(thread)
        .await
        .map_err(|_| ApiError::bad_request("session is unavailable"))?;
    let cwd = session["cwd"]
        .as_str()
        .ok_or_else(|| ApiError::bad_request("session has no workspace"))?;
    client
        .skills_list(FsPath::new(cwd))
        .await
        .map(Json)
        .map_err(|_| ApiError::backend())
}

async fn mcp(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    let thread = query.get("thread").map(String::as_str);
    client
        .mcp_status(thread)
        .await
        .map(Json)
        .map_err(|_| ApiError::backend())
}

async fn read_session(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    client
        .read(&thread)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("invalid or unavailable session"))
}

async fn history(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    client
        .history(&thread)
        .await
        .map(|items| Json(Value::Array(items)))
        .map_err(|_| ApiError::bad_request("history is unavailable for this session"))
}

async fn new_session(
    State(state): State<AppState>,
    Json(body): Json<NewSessionRequest>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    let cwd = body.cwd.map(PathBuf::from);
    if cwd.as_ref().is_some_and(|path| !path.is_absolute()) {
        return Err(ApiError::bad_request("working directory must be absolute"));
    }
    client
        .start_thread(cwd.as_deref())
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("new session could not be created"))
}

async fn attach(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    client
        .attach_loaded(&thread)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("session is not loaded or exact attachment was refused"))
}

async fn resume(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    client
        .resume_thread(&thread)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("resume was refused or requires reconciliation"))
}

async fn archive(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    client
        .archive_thread(&thread)
        .await
        .map(|_| Json(json!({"archived": true})))
        .map_err(|_| ApiError::bad_request("session could not be archived"))
}

async fn compact(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    client
        .compact_thread(&thread)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("compaction was refused"))
}

async fn set_name(
    State(state): State<AppState>,
    Path(thread): Path<String>,
    Json(body): Json<NameRequest>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    client
        .set_thread_name(&thread, &body.name)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("session name was refused"))
}

async fn fork(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    client
        .fork_thread(&thread)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("fork was refused"))
}

async fn thread_settings(
    State(state): State<AppState>,
    Path(thread): Path<String>,
    Json(body): Json<SettingsRequest>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    let selected_model = body.model.clone();
    let selected_effort = body.effort.clone();
    let mut patch = serde_json::Map::new();
    if let Some(model) = selected_model
        .clone()
        .filter(|value| !value.trim().is_empty())
    {
        patch.insert("model".into(), json!(model));
    }
    if let Some(effort) = selected_effort
        .clone()
        .filter(|value| !value.trim().is_empty())
    {
        patch.insert("effort".into(), json!(effort));
    }
    if let Some(mode) = body.mode {
        if !matches!(mode.as_str(), "plan" | "default") {
            return Err(ApiError::bad_request("unsupported collaboration mode"));
        }
        let model = selected_model.ok_or_else(|| {
            ApiError::bad_request("model is required when selecting a collaboration mode")
        })?;
        patch.insert("collaborationMode".into(), json!({"mode": mode, "settings": {"model": model, "reasoning_effort": selected_effort}}));
    }
    if patch.is_empty() {
        return Err(ApiError::bad_request("no supported settings were provided"));
    }
    client
        .thread_settings(&thread, Value::Object(patch))
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("session settings were refused"))
}

async fn turn_settings(
    State(state): State<AppState>,
    Path((thread, turn)): Path<(String, String)>,
    Json(body): Json<SettingsRequest>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    let mut patch = serde_json::Map::new();
    if let Some(model) = body.model {
        patch.insert("model".into(), json!(model));
    }
    if let Some(effort) = body.effort {
        patch.insert("effort".into(), json!(effort));
    }
    if patch.is_empty() {
        return Err(ApiError::bad_request(
            "no supported turn settings were provided",
        ));
    }
    client
        .turn_settings(&thread, &turn, Value::Object(patch))
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("active turn settings were refused"))
}

async fn goal_get(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    client
        .goal_get(&thread)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("goal is unavailable"))
}

async fn goal_set(
    State(state): State<AppState>,
    Path(thread): Path<String>,
    Json(body): Json<GoalRequest>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    if body
        .objective
        .as_deref()
        .is_some_and(|value| value.len() > 65_536)
    {
        return Err(ApiError::bad_request("goal objective is too long"));
    }
    let params = json!({"objective": body.objective, "status": body.status, "tokenBudget": body.token_budget});
    client
        .goal_set(&thread, params)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("goal update was refused"))
}

async fn goal_clear(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    client
        .goal_clear(&thread)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("goal clear was refused"))
}

async fn review(
    State(state): State<AppState>,
    Path(thread): Path<String>,
    Json(body): Json<ReviewRequest>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    let target = match body.target.as_str() {
        "uncommittedChanges" => json!({"type": "uncommittedChanges"}),
        "baseBranch" => {
            json!({"type": "baseBranch", "branch": body.value.ok_or_else(|| ApiError::bad_request("base branch is required"))?})
        }
        "commit" => {
            json!({"type": "commit", "sha": body.value.ok_or_else(|| ApiError::bad_request("commit is required"))?})
        }
        "custom" => {
            json!({"type": "custom", "instructions": body.value.ok_or_else(|| ApiError::bad_request("review instructions are required"))?})
        }
        _ => return Err(ApiError::bad_request("unsupported review target")),
    };
    client
        .review_start(&thread, target)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("review was refused"))
}

async fn approvals(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    if thread.trim().is_empty() || thread.chars().any(char::is_whitespace) {
        return Err(ApiError::bad_request("invalid session id"));
    }
    Ok(Json(
        json!({"approvals": client.pending_approvals(&thread)}),
    ))
}

async fn all_approvals(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    Ok(Json(json!({"approvals": client.all_pending_approvals()})))
}

async fn respond_approval(
    State(state): State<AppState>,
    Path(thread): Path<String>,
    Json(body): Json<ApprovalDecisionRequest>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    let decision = match body.decision.as_str() {
        "accept" => ApprovalDecision::Accept,
        "decline" => ApprovalDecision::Decline,
        "cancel" => ApprovalDecision::Cancel,
        _ => {
            return Err(ApiError::bad_request(
                "unsupported native approval decision",
            ))
        }
    };
    client
        .respond_approval(body.request_id, &thread, &body.turn_id, decision)
        .await
        .map(|_| Json(json!({"responded": true, "decision": body.decision})))
        .map_err(|_| {
            ApiError::bad_request("approval is stale, unavailable, or owned by another client")
        })
}

async fn files(
    State(state): State<AppState>,
    Path(thread): Path<String>,
    axum::extract::Query(query): axum::extract::Query<FileQuery>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    let requested = query.path.as_deref().unwrap_or(".");
    let path = workspace_path(&state, &thread, requested).await?;
    client
        .fs_read_directory(&path)
        .await
        .map(|value| Json(json!({"path": requested, "entries": value["entries"]})))
        .map_err(|_| ApiError::bad_request("directory is unavailable"))
}

async fn file(
    State(state): State<AppState>,
    Path(thread): Path<String>,
    axum::extract::Query(query): axum::extract::Query<FileQuery>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    let requested = query.path.as_deref().unwrap_or(".");
    let path = workspace_path(&state, &thread, requested).await?;
    let metadata = fs::metadata(&path).map_err(|_| ApiError::bad_request("file is unavailable"))?;
    if !metadata.is_file() {
        return Err(ApiError::bad_request("path is not a regular file"));
    }
    if metadata.len() > 512 * 1024 {
        return Err(ApiError::bad_request(
            "file exceeds the 512 KiB preview limit",
        ));
    }
    client
        .fs_read_file(&path)
        .await
        .map(|value| Json(json!({"path": requested, "sizeBytes": metadata.len(), "dataBase64": value["dataBase64"]})))
        .map_err(|_| ApiError::bad_request("file preview is unavailable"))
}

async fn changes(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let root = workspace_path(&state, &thread, ".").await?;
    let status = git_output(
        &root,
        &[
            "status",
            "--porcelain=v1",
            "--branch",
            "--untracked-files=all",
            "--",
            ".",
            ":(exclude)**/.env*",
            ":(exclude)**/.ssh/**",
            ":(exclude)**/*credential*",
            ":(exclude)**/*secret*",
            ":(exclude)**/*.pem",
            ":(exclude)**/*.key",
        ],
    )
    .await?;
    let diff = git_output(
        &root,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--unified=3",
            "--no-color",
            "--",
            ".",
            ":(exclude)**/.env*",
            ":(exclude)**/.ssh/**",
            ":(exclude)**/*credential*",
            ":(exclude)**/*secret*",
            ":(exclude)**/*.pem",
            ":(exclude)**/*.key",
        ],
    )
    .await?;
    Ok(Json(json!({"root": root, "status": status, "diff": diff})))
}

async fn git_output(root: &FsPath, operation: &[&str]) -> Result<String, ApiError> {
    let mut command = Command::new("git");
    command
        .arg("--no-optional-locks")
        .arg("-C")
        .arg(root)
        .args(["-c", "core.pager=cat"])
        .args(["-c", "diff.external="])
        .args(["-c", "core.attributesfile=/dev/null"])
        .args(operation)
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_PAGER", "cat")
        .env("GIT_TERMINAL_PROMPT", "0")
        .kill_on_drop(true)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = timeout(Duration::from_secs(5), command.output())
        .await
        .map_err(|_| ApiError::bad_request("workspace changes timed out"))?
        .map_err(|_| ApiError::bad_request("workspace changes are unavailable"))?;
    if !output.status.success() {
        return Err(ApiError::bad_request(
            "workspace is not a readable Git repository",
        ));
    }
    if output.stdout.len() > 1_000_000 {
        return Err(ApiError::bad_request(
            "workspace changes exceed the preview limit",
        ));
    }
    String::from_utf8(output.stdout)
        .map_err(|_| ApiError::bad_request("workspace changes are not valid text"))
}

async fn workspace_path(
    state: &AppState,
    thread: &str,
    requested: &str,
) -> Result<PathBuf, ApiError> {
    let client = state.client.require()?;
    if requested.is_empty() || FsPath::new(requested).is_absolute() {
        return Err(ApiError::bad_request(
            "file paths must be workspace-relative",
        ));
    }
    let session = client
        .read(thread)
        .await
        .map_err(|_| ApiError::bad_request("session is unavailable"))?;
    let cwd = session["cwd"]
        .as_str()
        .ok_or_else(|| ApiError::bad_request("session has no workspace"))?;
    let root =
        fs::canonicalize(cwd).map_err(|_| ApiError::bad_request("workspace is unavailable"))?;
    let requested_path = FsPath::new(requested);
    if requested != "."
        && requested_path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(ApiError::bad_request("unsafe workspace path"));
    }
    if requested_path.components().any(|component| {
        component
            .as_os_str()
            .to_str()
            .is_some_and(is_sensitive_name)
    }) {
        return Err(ApiError::bad_request("sensitive workspace path is blocked"));
    }
    let candidate = root.join(requested_path);
    let metadata = fs::symlink_metadata(&candidate)
        .map_err(|_| ApiError::bad_request("path is unavailable"))?;
    if metadata.file_type().is_symlink() {
        return Err(ApiError::bad_request("symlink traversal is blocked"));
    }
    let canonical =
        fs::canonicalize(&candidate).map_err(|_| ApiError::bad_request("path is unavailable"))?;
    if !canonical.starts_with(&root)
        || is_sensitive_name(
            canonical
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default(),
        )
    {
        return Err(ApiError::bad_request(
            "path is outside the workspace boundary",
        ));
    }
    Ok(canonical)
}

fn is_sensitive_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == ".env"
        || lower.starts_with(".env.")
        || lower == ".ssh"
        || lower == ".codex"
        || lower == ".git-credentials"
        || lower == "auth.json"
        || lower.contains("credential")
        || lower.contains("secret")
        || lower.ends_with(".pem")
        || lower.ends_with(".key")
        || lower == "id_rsa"
        || lower == "id_ed25519"
}

async fn start_turn(
    State(state): State<AppState>,
    Path(thread): Path<String>,
    Json(body): Json<TextRequest>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    let (inputs, paths) = state
        .attachments
        .prepare(&thread, &body.attachments)
        .map_err(|_| ApiError::bad_request("attachment validation failed"))?;
    let result = client
        .start_turn_with_inputs(&thread, &body.text, inputs)
        .await;
    let result = match result {
        Ok(result) => result,
        Err(_) => {
            AttachmentStore::remove_paths(paths);
            return Err(ApiError::bad_request("task could not be started"));
        }
    };
    if let Some(turn) = result["turn"]["id"].as_str() {
        state.attachments.register(&thread, turn, paths);
    } else {
        AttachmentStore::remove_paths(paths);
        return Err(ApiError::bad_request("task response had no valid turn id"));
    }
    Ok(Json(result))
}

async fn steer(
    State(state): State<AppState>,
    Path((thread, turn)): Path<(String, String)>,
    Json(body): Json<TextRequest>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    if !body.attachments.is_empty() {
        return Err(ApiError::bad_request(
            "attachments are supported only when starting a new turn",
        ));
    }
    client
        .steer(&thread, &turn, &body.text)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("steering was refused for this turn"))
}

async fn interrupt(
    State(state): State<AppState>,
    Path((thread, turn)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let client = state.client.require()?;
    client
        .interrupt(&thread, &turn)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("interruption was refused for this turn"))
}

async fn events_ws(
    State(state): State<AppState>,
    Path(thread): Path<String>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    if !authenticated(&headers, &state.auth) {
        return Err(ApiError::unauthorized());
    }
    if thread.trim().is_empty() || thread.chars().any(char::is_whitespace) {
        return Err(ApiError::bad_request("invalid session id"));
    }
    let token = bearer(&headers)
        .or_else(|| cookie(&headers, &state.auth))
        .ok_or_else(ApiError::unauthorized)?;
    let events = state.events.subscribe();
    Ok(ws.on_upgrade(move |socket| stream_events(socket, thread, events, state.auth, token)))
}

async fn stream_events(
    mut socket: WebSocket,
    thread: String,
    mut events: broadcast::Receiver<Value>,
    auth: Arc<AuthState>,
    token: String,
) {
    let mut auth_check = tokio::time::interval(Duration::from_secs(2));
    loop {
        tokio::select! {
            _ = auth_check.tick() => {
                if !auth_token_valid(&token, &auth) {
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
            }
            event = events.recv() => {
                match event {
                    Ok(event) if relevant_event(&event, &thread) => {
                        if socket.send(Message::Text(event.to_string().into())).await.is_err() { break; }
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let gap = json!({"method": "pilot/event-gap", "params": {"threadId": thread, "message": "events were dropped; refresh session history"}});
                        if socket.send(Message::Text(gap.to_string().into())).await.is_err() { break; }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }
}

impl AuthState {
    fn allow_pair(&self, key: &str) -> bool {
        let Ok(mut attempts) = self.attempts.lock() else {
            return false;
        };
        let now = Instant::now();
        let recent = attempts.entry(key.to_owned()).or_default();
        recent.retain(|time| now.duration_since(*time) < PAIR_WINDOW);
        if recent.len() >= PAIR_LIMIT {
            return false;
        }
        recent.push(now);
        true
    }
}

fn authenticated(headers: &HeaderMap, auth: &AuthState) -> bool {
    authenticated_device(headers, auth).is_some()
}

fn auth_token_valid(token: &str, auth: &AuthState) -> bool {
    let token_hash = hash_secret(token);
    auth.config
        .lock()
        .map(|config| {
            config
                .devices
                .iter()
                .any(|device| constant_time_eq(&device.token_hash, &token_hash))
        })
        .unwrap_or(false)
}

fn authenticated_device(headers: &HeaderMap, auth: &AuthState) -> Option<String> {
    let token = bearer(headers).or_else(|| cookie(headers, auth))?;
    let token_hash = hash_secret(&token);
    let mut config = auth.config.lock().ok()?;
    let device = config
        .devices
        .iter_mut()
        .find(|device| constant_time_eq(&device.token_hash, &token_hash))?;
    let id = device.id.clone();
    if now().saturating_sub(device.last_seen) >= TOKEN_TOUCH_INTERVAL {
        device.last_seen = now();
        let snapshot = config.clone();
        drop(config);
        let _ = save_config(&auth.path, &snapshot);
    }
    Some(id)
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn cookie(headers: &HeaderMap, auth: &AuthState) -> Option<String> {
    let value = headers.get(header::COOKIE)?.to_str().ok()?;
    cookie_value(value, &auth.cookie_name).or_else(|| cookie_value(value, "cp_auth"))
}

fn cookie_value(header_value: &str, name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    header_value
        .split(';')
        .find_map(|part| part.trim().strip_prefix(&prefix))
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn client_key(headers: &HeaderMap) -> String {
    headers
        .get(header::FORWARDED)
        .or_else(|| headers.get("x-forwarded-for"))
        .and_then(|value| value.to_str().ok())
        .unwrap_or("local")
        .chars()
        .take(128)
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CanonicalOrigin {
    scheme: String,
    host: String,
    port: u16,
}

fn origin_allowed(headers: &HeaderMap, uri: &Uri, version: Version, auth: &AuthState) -> bool {
    let Some(origin_header) = headers.get(header::ORIGIN) else {
        return true;
    };
    let Some(origin) = origin_header.to_str().ok() else {
        return reject_origin(headers, uri, version, "origin is not valid UTF-8");
    };
    if origin.eq_ignore_ascii_case("null") {
        return reject_origin(headers, uri, version, "null origin");
    }
    let Some(parsed_origin) = parse_origin(origin) else {
        return reject_origin(headers, uri, version, "malformed origin");
    };

    let transport_scheme = if auth.secure_cookie { "https" } else { "http" };
    if let Some(uri_scheme) = uri.scheme_str() {
        if !uri_scheme.eq_ignore_ascii_case(transport_scheme) {
            return reject_origin(headers, uri, version, "URI scheme conflicts with transport");
        }
    }
    let scheme = uri.scheme_str().unwrap_or(transport_scheme);
    let uri_authority = uri.authority().map(ToString::to_string);
    let host_header = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let uri_origin = uri_authority
        .as_deref()
        .and_then(|authority| canonical_authority(scheme, authority));
    if uri_authority.is_some() && uri_origin.is_none() {
        return reject_origin(headers, uri, version, "malformed URI authority");
    }
    let host_origin = host_header
        .as_deref()
        .and_then(|authority| canonical_authority(scheme, authority));
    if host_header.is_some() && host_origin.is_none() {
        return reject_origin(headers, uri, version, "malformed Host authority");
    }
    if let (Some(uri_origin), Some(host_origin)) = (&uri_origin, &host_origin) {
        if uri_origin != host_origin {
            return reject_origin(headers, uri, version, "conflicting URI authority and Host");
        }
    }
    let authority_origin = uri_origin.or(host_origin);

    if trusted_origins()
        .iter()
        .any(|trusted| trusted == &parsed_origin)
    {
        return true;
    }
    let Some(authority_origin) = authority_origin else {
        return reject_origin(
            headers,
            uri,
            version,
            "no authority and origin is not explicitly trusted",
        );
    };
    if parsed_origin == authority_origin {
        true
    } else {
        reject_origin(
            headers,
            uri,
            version,
            "origin does not match request authority",
        )
    }
}

fn parse_origin(value: &str) -> Option<CanonicalOrigin> {
    let parsed = url::Url::parse(value).ok()?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || (!parsed.path().is_empty() && parsed.path() != "/")
    {
        return None;
    }
    let host = parsed.host_str()?.to_ascii_lowercase();
    let port = parsed.port_or_known_default()?;
    Some(CanonicalOrigin {
        scheme: parsed.scheme().to_ascii_lowercase(),
        host,
        port,
    })
}

fn canonical_authority(scheme: &str, authority: &str) -> Option<CanonicalOrigin> {
    parse_origin(&format!("{scheme}://{authority}"))
}

fn trusted_origins() -> Vec<CanonicalOrigin> {
    std::env::var("CODEXPILOT_TRUSTED_ORIGINS")
        .ok()
        .map(|origins| {
            origins
                .split(',')
                .filter_map(|origin| parse_origin(origin.trim()))
                .collect()
        })
        .unwrap_or_default()
}

fn reject_origin(headers: &HeaderMap, uri: &Uri, version: Version, reason: &str) -> bool {
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| parse_origin(value).map(|_| value))
        .unwrap_or("<invalid>");
    let authority = uri.authority().map(ToString::to_string).unwrap_or_default();
    eprintln!(
        "codexpilot_origin_reject httpVersion={version:?} origin={} hostPresent={} uriAuthority={} reason={reason}",
        origin.chars().take(256).collect::<String>(),
        headers.contains_key(header::HOST),
        authority.chars().take(256).collect::<String>(),
    );
    false
}

fn set_auth_cookie(headers: &mut HeaderMap, cookie_name: &str, token: &str, secure: bool) {
    let suffix = if secure { "; Secure" } else { "" };
    let value = format!(
        "{cookie_name}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age=2592000{suffix}"
    );
    if let Ok(value) = HeaderValue::from_str(&value) {
        headers.insert(header::SET_COOKIE, value);
    }
}

fn clear_auth_cookie(headers: &mut HeaderMap, cookie_name: &str, secure: bool) {
    let suffix = if secure { "; Secure" } else { "" };
    let value = format!("{cookie_name}=; Max-Age=0; Path=/; HttpOnly; SameSite=Strict{suffix}");
    if let Ok(value) = HeaderValue::from_str(&value) {
        headers.insert(header::SET_COOKIE, value);
    }
}

fn installation_cookie_name(installation_id: &str) -> String {
    format!("cp_auth_{}", &hash_secret(installation_id)[..24])
}

fn hash_secret(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn constant_time_eq(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    let mut difference = (left.len() ^ right.len()) as u8;
    for index in 0..left.len().max(right.len()) {
        difference |=
            left.get(index).copied().unwrap_or(0) ^ right.get(index).copied().unwrap_or(0);
    }
    difference == 0
}

fn device_name(value: Option<&str>) -> String {
    let name = value.unwrap_or("CodexPilot device").trim();
    if name.is_empty() {
        return "CodexPilot device".to_owned();
    }
    name.chars().take(64).collect()
}

fn new_pairing_challenge() -> Result<PairingChallenge> {
    Ok(PairingChallenge {
        code: random_hex(5)?,
        expires_at: now() + PAIRING_TTL.as_secs() as i64,
        attempts: 0,
    })
}

fn record_security_event(config: &mut AuthConfig, event: &str, device_id: Option<&str>) {
    config.security_events.push(SecurityEvent {
        event: event.to_owned(),
        at: now(),
        device_id: device_id.map(str::to_owned),
    });
    if config.security_events.len() > 200 {
        let remove = config.security_events.len() - 200;
        config.security_events.drain(0..remove);
    }
}

fn push_endpoint_allowed(endpoint: &str) -> bool {
    let Some(rest) = endpoint.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    if host.is_empty() || host.contains('@') || host.contains(':') || !host.contains('.') {
        return false;
    }
    [
        "web.push.apple.com",
        "updates.push.services.mozilla.com",
        "fcm.googleapis.com",
    ]
    .iter()
    .any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")))
}

fn valid_push_keys(keys: &PushKeys) -> bool {
    let p256dh = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&keys.p256dh);
    let auth = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&keys.auth);
    matches!(p256dh, Ok(value) if value.len() == 65)
        && matches!(auth, Ok(value) if value.len() == 16)
}

fn default_config_path() -> Result<PathBuf> {
    platform::default_config_path()
}

fn load_or_create_config(path: &FsPath) -> Result<AuthConfig> {
    if path.exists() {
        let bytes = fs::read(path)
            .with_context(|| format!("read auth configuration at {}", path.display()))?;
        let mut config: AuthConfig =
            serde_json::from_slice(&bytes).context("invalid CodexPilot auth configuration")?;
        let needs_migration = config.version < AUTH_SCHEMA_VERSION;
        let mut changed = false;
        if needs_migration {
            backup_config(path, &bytes)?;
            if config.version < LEGACY_AUTH_SCHEMA_VERSION {
                if let Some(token) = config.legacy_auth_token.take() {
                    let device_id = config.legacy_device_id.take().unwrap_or(random_hex(12)?);
                    config.devices.push(DeviceRecord {
                        id: device_id,
                        name: "Existing device".to_owned(),
                        created_at: now(),
                        last_seen: now(),
                        token_hash: hash_secret(&token),
                    });
                    config.pairing = None;
                } else if config.devices.is_empty() && !config.pairing_code.is_empty() {
                    config.pairing = Some(PairingChallenge {
                        code: config.pairing_code.clone(),
                        expires_at: now() + PAIRING_TTL.as_secs() as i64,
                        attempts: 0,
                    });
                }
                config.pairing_code.clear();
                config.security_events = Vec::new();
                config.push_subscriptions = Vec::new();
                config.push_preferences = HashMap::new();
            }
            config.version = AUTH_SCHEMA_VERSION;
            changed = true;
        }
        if config.version == 0 {
            config.version = AUTH_SCHEMA_VERSION;
            changed = true;
        }
        if config.host_id.is_none() {
            config.host_id = Some(random_hex(16)?);
            changed = true;
        }
        if config.installation_id.is_none() {
            config.installation_id = Some(random_hex(16)?);
            changed = true;
        }
        if changed {
            save_config(path, &config)?;
        }
        if config.devices.is_empty() && config.pairing.is_none() {
            config.pairing = Some(new_pairing_challenge()?);
            save_config(path, &config)?;
        }
        return Ok(config);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let config = AuthConfig {
        version: AUTH_SCHEMA_VERSION,
        pairing_code: random_hex(5)?,
        legacy_auth_token: None,
        legacy_device_id: None,
        devices: Vec::new(),
        pairing: None,
        host_id: Some(random_hex(16)?),
        installation_id: Some(random_hex(16)?),
        host_name: None,
        security_events: Vec::new(),
        push_subscriptions: Vec::new(),
        push_preferences: HashMap::new(),
    };
    let mut config = config;
    config.pairing = Some(PairingChallenge {
        code: config.pairing_code.clone(),
        expires_at: now() + PAIRING_TTL.as_secs() as i64,
        attempts: 0,
    });
    config.pairing_code.clear();
    save_config(path, &config)?;
    Ok(config)
}

fn backup_config(path: &FsPath, bytes: &[u8]) -> Result<()> {
    let backup = path.with_extension("json.phase4h-legacy.bak");
    if backup.exists() {
        return Ok(());
    }
    fs::write(&backup, bytes)?;
    #[cfg(unix)]
    fs::set_permissions(&backup, fs::Permissions::from_mode(0o600))?;
    Ok(())
}

fn save_config(path: &FsPath, config: &AuthConfig) -> Result<()> {
    let data = serde_json::to_vec_pretty(config)?;
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600))?;
    }
    fs::rename(temporary, path)?;
    Ok(())
}

fn random_hex(bytes: usize) -> Result<String> {
    let mut value = vec![0u8; bytes];
    random_fill(&mut value).context("secure random generation failed")?;
    Ok(value.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn auth(token: Option<&str>) -> AuthState {
        AuthState {
            path: PathBuf::from("/tmp/codexpilot-test-config"),
            config: Mutex::new(AuthConfig {
                version: AUTH_SCHEMA_VERSION,
                pairing_code: "pair".to_owned(),
                legacy_auth_token: None,
                legacy_device_id: None,
                devices: token
                    .map(|value| {
                        vec![DeviceRecord {
                            id: "device".to_owned(),
                            name: "Test device".to_owned(),
                            created_at: now(),
                            last_seen: now(),
                            token_hash: hash_secret(value),
                        }]
                    })
                    .unwrap_or_default(),
                pairing: None,
                host_id: Some("host".to_owned()),
                installation_id: Some("installation".to_owned()),
                host_name: None,
                security_events: Vec::new(),
                push_subscriptions: Vec::new(),
                push_preferences: HashMap::new(),
            }),
            attempts: Mutex::new(HashMap::new()),
            secure_cookie: false,
            cookie_name: installation_cookie_name("installation"),
        }
    }

    #[test]
    fn pairing_rate_limit_is_bounded_per_client_key() {
        let state = auth(None);
        assert!(state.allow_pair("one"));
        assert!(state.allow_pair("one"));
        assert!(state.allow_pair("one"));
        assert!(state.allow_pair("one"));
        assert!(state.allow_pair("one"));
        assert!(!state.allow_pair("one"));
        assert!(state.allow_pair("two"));
    }

    #[test]
    fn origin_check_rejects_cross_site_mutation() {
        let state = auth(None);
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8787"));
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.example"),
        );
        assert!(!origin_allowed(
            &headers,
            &Uri::from_static("/api/auth/pair"),
            Version::HTTP_11,
            &state,
        ));
    }

    #[test]
    fn websocket_origin_check_rejects_cross_site_cookie_access() {
        let state = auth(Some("redacted-test-token"));
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("pilot.example"));
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://attacker.example"),
        );
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("cp_auth=redacted-test-token"),
        );
        assert!(!origin_allowed(
            &headers,
            &Uri::from_static("/api/events/thread"),
            Version::HTTP_11,
            &state,
        ));
    }

    #[test]
    fn http2_authority_allows_origin_without_host_header() {
        let mut state = auth(None);
        state.secure_cookie = true;
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://pilot.example:9443"),
        );
        assert!(origin_allowed(
            &headers,
            &Uri::from_static("https://pilot.example:9443/api/auth/pair"),
            Version::HTTP_2,
            &state,
        ));
    }

    #[test]
    fn trusted_origin_is_independent_of_host_header() {
        std::env::set_var("CODEXPILOT_TRUSTED_ORIGINS", "https://trusted.example:443");
        let state = auth(None);
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://trusted.example"),
        );
        assert!(origin_allowed(
            &headers,
            &Uri::from_static("/api/auth/pair"),
            Version::HTTP_2,
            &state,
        ));
        std::env::remove_var("CODEXPILOT_TRUSTED_ORIGINS");
    }

    #[test]
    fn origin_rejects_null_malformed_and_conflicting_authority() {
        let state = auth(None);
        let uri = Uri::from_static("https://pilot.example:9443/api/auth/pair");
        for value in ["null", "not-an-origin", "https://pilot.example:9443/path"] {
            let mut headers = HeaderMap::new();
            headers.insert(header::ORIGIN, HeaderValue::from_str(value).unwrap());
            assert!(!origin_allowed(&headers, &uri, Version::HTTP_2, &state));
        }
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://pilot.example:9443"),
        );
        headers.insert(header::HOST, HeaderValue::from_static("other.example:9443"));
        assert!(!origin_allowed(&headers, &uri, Version::HTTP_2, &state));
    }

    #[test]
    fn cookie_auth_requires_exact_token() {
        let state = auth(Some("secret-token"));
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("cp_auth=secret-token"),
        );
        assert!(authenticated(&headers, &state));
        headers.insert(header::COOKIE, HeaderValue::from_static("cp_auth=other"));
        assert!(!authenticated(&headers, &state));
    }

    #[test]
    fn device_tokens_are_hashed_and_revocation_is_independent() {
        let state = auth(Some("secret-token"));
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("cp_auth=secret-token"),
        );
        assert_eq!(
            authenticated_device(&headers, &state).as_deref(),
            Some("device")
        );
        state.config.lock().unwrap().devices.clear();
        assert!(!authenticated(&headers, &state));
    }

    #[test]
    fn pairing_challenges_expire_and_push_endpoints_are_allowlisted() {
        let challenge = new_pairing_challenge().unwrap();
        assert!(challenge.expires_at > now());
        assert!(push_endpoint_allowed(
            "https://web.push.apple.com/3/device/test"
        ));
        assert!(!push_endpoint_allowed(
            "http://web.push.apple.com/3/device/test"
        ));
        assert!(!push_endpoint_allowed("https://127.0.0.1/push"));
    }

    #[test]
    fn native_push_events_are_generic_and_identity_bound() {
        let event = json!({
            "method": "turn/completed",
            "params": {"threadId": "thread-a", "turn": {"id": "turn-a"}}
        });
        let notification = push_notification(&event).expect("completed turn notification");
        assert_eq!(notification.kind, "completed");
        assert_eq!(notification.id, "turn/completed:thread-a:turn-a");
        assert_eq!(notification.payload, br#"{"kind":"completed"}"#);
        assert!(!String::from_utf8_lossy(&notification.payload).contains("thread-a"));

        let duplicate = push_notification(&event).expect("duplicate event parses");
        assert_eq!(notification.id, duplicate.id);
        assert_eq!(notification.topic, duplicate.topic);
    }

    #[test]
    fn goal_notification_requires_native_complete_status() {
        let active = json!({
            "method": "thread/goal/updated",
            "params": {"threadId": "thread-a", "goal": {"status": "active"}}
        });
        assert!(push_notification(&active).is_none());
        let complete = json!({
            "method": "thread/goal/updated",
            "params": {"threadId": "thread-a", "goal": {"status": "complete"}}
        });
        assert_eq!(push_notification(&complete).unwrap().kind, "goal");
    }

    #[test]
    fn legacy_auth_migration_preserves_cookie_and_creates_restricted_backup() {
        let path = std::env::temp_dir().join(format!(
            "codexpilot-auth-migration-{}.json",
            random_hex(6).unwrap()
        ));
        let backup = path.with_extension("json.phase4h-legacy.bak");
        fs::write(&path, r#"{"pairing_code":"1234567890","auth_token":"legacy-secret","device_id":"legacy-device"}"#).unwrap();
        let config = load_or_create_config(&path).unwrap();
        assert_eq!(config.version, AUTH_SCHEMA_VERSION);
        assert_eq!(config.devices.len(), 1);
        assert_eq!(config.devices[0].id, "legacy-device");
        assert_eq!(config.devices[0].token_hash, hash_secret("legacy-secret"));
        assert!(backup.exists());
        assert!(config.pairing.is_none());
        let migrated = fs::read_to_string(&path).unwrap();
        assert!(!migrated.contains("legacy-secret"));
        assert!(!migrated.contains("auth_token"));
        let _ = fs::remove_file(path);
        let _ = fs::remove_file(backup);
    }

    #[test]
    fn installation_identity_migration_preserves_devices_and_push_state() {
        let path = std::env::temp_dir().join(format!(
            "codexpilot-auth-installation-migration-{}.json",
            random_hex(6).unwrap()
        ));
        let original = json!({
            "version": LEGACY_AUTH_SCHEMA_VERSION,
            "devices": [{
                "id": "existing-device",
                "name": "Existing device",
                "created_at": 1,
                "last_seen": 2,
                "token_hash": hash_secret("existing-token")
            }],
            "push_subscriptions": [{
                "device_id": "existing-device",
                "endpoint": "https://updates.push.apple.com/synthetic",
                "keys": null,
                "created_at": 1,
                "last_seen": 2,
                "delivered_events": []
            }]
        });
        fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
        let migrated = load_or_create_config(&path).unwrap();
        let installation_id = migrated.installation_id.clone().unwrap();
        assert_eq!(migrated.version, AUTH_SCHEMA_VERSION);
        assert_eq!(migrated.devices.len(), 1);
        assert_eq!(migrated.devices[0].id, "existing-device");
        assert_eq!(migrated.push_subscriptions.len(), 1);
        assert_eq!(
            load_or_create_config(&path).unwrap().installation_id,
            Some(installation_id)
        );
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(path.with_extension("json.phase4h-legacy.bak"));
    }

    #[test]
    fn installation_cookie_names_are_stable_and_distinct() {
        assert_eq!(
            installation_cookie_name("installation-a"),
            installation_cookie_name("installation-a")
        );
        assert_ne!(
            installation_cookie_name("installation-a"),
            installation_cookie_name("installation-b")
        );
        assert!(installation_cookie_name("installation-a").starts_with("cp_auth_"));
    }

    #[test]
    fn random_pairing_material_has_expected_hex_length() {
        let value = random_hex(5).expect("OS randomness");
        assert_eq!(value.len(), 10);
        assert!(value.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }

    #[test]
    fn reverse_proxy_cookie_can_be_marked_secure() {
        let mut headers = HeaderMap::new();
        set_auth_cookie(&mut headers, "cp_auth_installation", "token", true);
        let cookie = headers
            .get(header::SET_COOKIE)
            .and_then(|value| value.to_str().ok())
            .expect("set-cookie header");
        assert!(cookie.contains("Secure"));
    }

    #[test]
    fn image_validation_is_content_based() {
        assert!(valid_image_bytes(
            "image/png",
            &[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n']
        ));
        assert!(!valid_image_bytes("image/png", b"not an image"));
        assert!(valid_image_bytes("image/jpeg", &[0xff, 0xd8, 0xff, 0xe0]));
        assert!(!valid_image_bytes("image/jpeg", &[0x89, b'P', b'N', b'G']));
    }

    #[test]
    fn sensitive_workspace_names_are_blocked() {
        assert!(is_sensitive_name(".env"));
        assert!(is_sensitive_name("id_ed25519"));
        assert!(is_sensitive_name("client-secret.pem"));
        assert!(!is_sensitive_name("README.md"));
    }

    #[test]
    fn github_remote_parser_accepts_only_github_repository_shapes() {
        assert_eq!(
            parse_github_remote("git@github.com:owner/repo.git").unwrap()["fullName"],
            "owner/repo"
        );
        assert_eq!(
            parse_github_remote("https://github.com/owner/repo").unwrap()["url"],
            "https://github.com/owner/repo"
        );
        assert!(parse_github_remote("https://example.com/owner/repo").is_none());
        assert!(parse_github_remote("https://github.com/owner/repo/extra").is_none());
        assert!(parse_github_remote("https://github.com/owner/repo?token=secret").is_none());
    }
}
