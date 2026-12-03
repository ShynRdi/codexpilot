use anyhow::{bail, Context, Result};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, State,
    },
    http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use axum_server::tls_rustls::RustlsConfig;
use getrandom::fill as random_fill;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    net::SocketAddr,
    path::{Path as FsPath, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::broadcast;
use tower_http::{services::ServeDir, set_header::SetResponseHeaderLayer};

use codexpilot::{commands, relevant_event, Client, CODEX_PROTOCOL_VERSION};

const COOKIE_NAME: &str = "cp_auth";
const PAIR_WINDOW: Duration = Duration::from_secs(60);
const PAIR_LIMIT: usize = 5;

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
    client: Client,
    events: broadcast::Sender<Value>,
    auth: Arc<AuthState>,
}

#[derive(Debug, Serialize, Deserialize)]
struct AuthConfig {
    pairing_code: String,
    auth_token: Option<String>,
    device_id: Option<String>,
}

struct AuthState {
    path: PathBuf,
    config: Mutex<AuthConfig>,
    attempts: Mutex<HashMap<String, Vec<Instant>>>,
    secure_cookie: bool,
}

#[derive(Debug)]
struct ApiError {
    status: StatusCode,
    message: &'static str,
}

impl ApiError {
    fn bad_request(message: &'static str) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message,
        }
    }

    fn unauthorized() -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            message: "authentication required",
        }
    }

    fn forbidden() -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            message: "request origin is not allowed",
        }
    }

    fn conflict(message: &'static str) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            message,
        }
    }

    fn backend() -> Self {
        Self {
            status: StatusCode::BAD_GATEWAY,
            message: "Codex daemon request failed",
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({"error": self.message}))).into_response()
    }
}

#[derive(Debug, Deserialize)]
struct PairRequest {
    code: String,
}

#[derive(Debug, Deserialize)]
struct NewSessionRequest {
    cwd: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TextRequest {
    text: String,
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

pub async fn run(client: Client, options: ServerOptions) -> Result<()> {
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
    let secure_cookie = options.tls_cert.is_some() || options.secure_cookies;
    if auth_config.auth_token.is_none() {
        eprintln!(
            "codexpilot_pairing_code={} (one-time local device pairing; do not share)",
            auth_config.pairing_code
        );
    }
    let auth = Arc::new(AuthState {
        path: config_path,
        config: Mutex::new(auth_config),
        attempts: Mutex::new(HashMap::new()),
        secure_cookie,
    });
    let (events, _) = broadcast::channel(2048);
    let mut daemon_events = client.events();
    let event_tx = events.clone();
    tokio::spawn(async move {
        loop {
            match daemon_events.recv().await {
                Ok(event) => {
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

    let state = AppState {
        client,
        events,
        auth,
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
        .route("/capabilities", get(capabilities))
        .route("/models", get(models))
        .route("/usage", get(usage))
        .route("/skills", get(skills))
        .route("/mcp", get(mcp))
        .route("/sessions", get(sessions).post(new_session))
        .route("/sessions/{thread}", get(read_session))
        .route("/sessions/{thread}/history", get(history))
        .route("/sessions/{thread}/attach", post(attach))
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
        .route(
            "/sessions/{thread}/turns/{turn}/settings",
            post(turn_settings),
        )
        .route("/sessions/{thread}/turns", post(start_turn))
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
    Json(json!({"ok": true, "service": "codexpilot"}))
}

async fn capabilities() -> Json<Value> {
    Json(json!({
        "codexProtocolVersion": CODEX_PROTOCOL_VERSION,
        "commands": commands::registry(),
        "offlineResume": {"supported": false, "reason": "Safe ownership and concurrent-writer guarantees are not established."},
        "remoteApproval": {"supported": false, "reason": "Approval requests remain fail-closed in the native Codex client."}
    }))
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
    if public {
        return next.run(request).await;
    }
    if !authenticated(request.headers(), &state.auth) {
        return ApiError::unauthorized().into_response();
    }
    if request.method() != Method::GET && !origin_allowed(request.headers()) {
        return ApiError::forbidden().into_response();
    }
    next.run(request).await
}

async fn auth_state(State(state): State<AppState>) -> Json<Value> {
    let paired = state
        .auth
        .config
        .lock()
        .map(|config| config.auth_token.is_some())
        .unwrap_or(false);
    Json(json!({"paired": paired}))
}

async fn pair(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<PairRequest>,
) -> Result<Response, ApiError> {
    if !origin_allowed(&headers) {
        return Err(ApiError::forbidden());
    }
    let key = client_key(&headers);
    if !state.auth.allow_pair(&key) {
        return Err(ApiError {
            status: StatusCode::TOO_MANY_REQUESTS,
            message: "pairing temporarily rate limited",
        });
    }
    let mut config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    if config.auth_token.is_some() {
        return Err(ApiError::conflict(
            "device is already paired; revoke it before pairing again",
        ));
    }
    if body.code.trim() != config.pairing_code {
        return Err(ApiError::unauthorized());
    }
    let token = random_hex(32).map_err(|_| ApiError::backend())?;
    config.auth_token = Some(token.clone());
    config.device_id = Some(random_hex(12).map_err(|_| ApiError::backend())?);
    save_config(&state.auth.path, &config).map_err(|_| ApiError::backend())?;
    eprintln!("codexpilot_audit event=pair_success");
    let mut response = Json(json!({"paired": true})).into_response();
    set_auth_cookie(response.headers_mut(), &token, state.auth.secure_cookie);
    Ok(response)
}

async fn revoke(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, ApiError> {
    if !origin_allowed(&headers) {
        return Err(ApiError::forbidden());
    }
    let mut config = state.auth.config.lock().map_err(|_| ApiError::backend())?;
    config.auth_token = None;
    config.device_id = None;
    config.pairing_code = random_hex(5).map_err(|_| ApiError::backend())?;
    save_config(&state.auth.path, &config).map_err(|_| ApiError::backend())?;
    eprintln!("codexpilot_audit event=device_revoked");
    eprintln!(
        "codexpilot_pairing_code={} (device revoked)",
        config.pairing_code
    );
    let mut response = Json(json!({"paired": false})).into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_static("cp_auth=; Max-Age=0; Path=/; HttpOnly; SameSite=Strict"),
    );
    Ok(response)
}

async fn sessions(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    state.client.sessions().await.map(Json).map_err(|error| {
        eprintln!("codexpilot_audit event=sessions_error kind={error:#}");
        ApiError::backend()
    })
}

async fn models(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    state
        .client
        .model_list()
        .await
        .map(Json)
        .map_err(|_| ApiError::backend())
}

async fn usage(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let thread = query.get("thread").map(String::as_str);
    let usage = state
        .client
        .account_usage(thread)
        .await
        .map_err(|_| ApiError::backend())?;
    let rates = state
        .client
        .account_rate_limits()
        .await
        .map_err(|_| ApiError::backend())?;
    Ok(Json(json!({"usage": usage, "rateLimits": rates})))
}

async fn skills(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let thread = query
        .get("thread")
        .ok_or_else(|| ApiError::bad_request("thread is required"))?;
    let session = state
        .client
        .read(thread)
        .await
        .map_err(|_| ApiError::bad_request("session is unavailable"))?;
    let cwd = session["cwd"]
        .as_str()
        .ok_or_else(|| ApiError::bad_request("session has no workspace"))?;
    state
        .client
        .skills_list(FsPath::new(cwd))
        .await
        .map(Json)
        .map_err(|_| ApiError::backend())
}

async fn mcp(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let thread = query.get("thread").map(String::as_str);
    state
        .client
        .mcp_status(thread)
        .await
        .map(Json)
        .map_err(|_| ApiError::backend())
}

async fn read_session(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state
        .client
        .read(&thread)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("invalid or unavailable session"))
}

async fn history(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state
        .client
        .history(&thread)
        .await
        .map(|items| Json(Value::Array(items)))
        .map_err(|_| ApiError::bad_request("history is unavailable for this session"))
}

async fn new_session(
    State(state): State<AppState>,
    Json(body): Json<NewSessionRequest>,
) -> Result<Json<Value>, ApiError> {
    let cwd = body.cwd.map(PathBuf::from);
    if cwd.as_ref().is_some_and(|path| !path.is_absolute()) {
        return Err(ApiError::bad_request("working directory must be absolute"));
    }
    state
        .client
        .start_thread(cwd.as_deref())
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("new session could not be created"))
}

async fn attach(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state
        .client
        .attach_loaded(&thread)
        .await
        .map(Json)
        .map_err(|_| {
            ApiError::bad_request("session is not loaded; unloaded-session resume is disabled")
        })
}

async fn archive(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state
        .client
        .archive_thread(&thread)
        .await
        .map(|_| Json(json!({"archived": true})))
        .map_err(|_| ApiError::bad_request("session could not be archived"))
}

async fn compact(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state
        .client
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
    state
        .client
        .set_thread_name(&thread, &body.name)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("session name was refused"))
}

async fn fork(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state
        .client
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
    state
        .client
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
    state
        .client
        .turn_settings(&thread, &turn, Value::Object(patch))
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("active turn settings were refused"))
}

async fn goal_get(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state
        .client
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
    if body
        .objective
        .as_deref()
        .is_some_and(|value| value.len() > 65_536)
    {
        return Err(ApiError::bad_request("goal objective is too long"));
    }
    let params = json!({"objective": body.objective, "status": body.status, "tokenBudget": body.token_budget});
    state
        .client
        .goal_set(&thread, params)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("goal update was refused"))
}

async fn goal_clear(
    State(state): State<AppState>,
    Path(thread): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state
        .client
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
    state
        .client
        .review_start(&thread, target)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("review was refused"))
}

async fn start_turn(
    State(state): State<AppState>,
    Path(thread): Path<String>,
    Json(body): Json<TextRequest>,
) -> Result<Json<Value>, ApiError> {
    state
        .client
        .start_turn(&thread, &body.text)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("task could not be started"))
}

async fn steer(
    State(state): State<AppState>,
    Path((thread, turn)): Path<(String, String)>,
    Json(body): Json<TextRequest>,
) -> Result<Json<Value>, ApiError> {
    state
        .client
        .steer(&thread, &turn, &body.text)
        .await
        .map(Json)
        .map_err(|_| ApiError::bad_request("steering was refused for this turn"))
}

async fn interrupt(
    State(state): State<AppState>,
    Path((thread, turn)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    state
        .client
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
    let events = state.events.subscribe();
    Ok(ws.on_upgrade(move |socket| stream_events(socket, thread, events)))
}

async fn stream_events(
    mut socket: WebSocket,
    thread: String,
    mut events: broadcast::Receiver<Value>,
) {
    loop {
        match events.recv().await {
            Ok(event) if relevant_event(&event, &thread) => {
                if socket
                    .send(Message::Text(event.to_string().into()))
                    .await
                    .is_err()
                {
                    break;
                }
            }
            Ok(_) => {}
            Err(broadcast::error::RecvError::Lagged(_)) => {
                let gap = json!({
                    "method": "pilot/event-gap",
                    "params": {"threadId": thread, "message": "events were dropped; refresh session history"}
                });
                if socket
                    .send(Message::Text(gap.to_string().into()))
                    .await
                    .is_err()
                {
                    break;
                }
            }
            Err(broadcast::error::RecvError::Closed) => break,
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
    let Some(expected) = auth
        .config
        .lock()
        .ok()
        .and_then(|config| config.auth_token.clone())
    else {
        return false;
    };
    bearer(headers).as_deref() == Some(expected.as_str())
        || cookie(headers).as_deref() == Some(expected.as_str())
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            value
                .split(';')
                .find_map(|part| part.trim().strip_prefix("cp_auth="))
        })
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

fn origin_allowed(headers: &HeaderMap) -> bool {
    let Some(origin) = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
    else {
        return true;
    };
    let Some(host) = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    let same_origin = origin == format!("http://{host}") || origin == format!("https://{host}");
    let configured = std::env::var("CODEXPILOT_TRUSTED_ORIGINS")
        .ok()
        .is_some_and(|origins| {
            origins
                .split(',')
                .map(str::trim)
                .any(|allowed| allowed == origin)
        });
    same_origin || configured
}

fn set_auth_cookie(headers: &mut HeaderMap, token: &str, secure: bool) {
    let suffix = if secure { "; Secure" } else { "" };
    let value = format!(
        "{COOKIE_NAME}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age=2592000{suffix}"
    );
    if let Ok(value) = HeaderValue::from_str(&value) {
        headers.insert(header::SET_COOKIE, value);
    }
}

fn default_config_path() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .context("XDG_CONFIG_HOME or HOME required")?;
    Ok(base.join("codexpilot/config.json"))
}

fn load_or_create_config(path: &FsPath) -> Result<AuthConfig> {
    if path.exists() {
        let bytes = fs::read(path)
            .with_context(|| format!("read auth configuration at {}", path.display()))?;
        let config: AuthConfig =
            serde_json::from_slice(&bytes).context("invalid CodexPilot auth configuration")?;
        if config.pairing_code.is_empty() {
            bail!("auth configuration has no pairing code");
        }
        return Ok(config);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let config = AuthConfig {
        pairing_code: random_hex(5)?,
        auth_token: None,
        device_id: None,
    };
    save_config(path, &config)?;
    Ok(config)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn auth(token: Option<&str>) -> AuthState {
        AuthState {
            path: PathBuf::from("/tmp/codexpilot-test-config"),
            config: Mutex::new(AuthConfig {
                pairing_code: "pair".to_owned(),
                auth_token: token.map(str::to_owned),
                device_id: None,
            }),
            attempts: Mutex::new(HashMap::new()),
            secure_cookie: false,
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
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8787"));
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.example"),
        );
        assert!(!origin_allowed(&headers));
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
    fn random_pairing_material_has_expected_hex_length() {
        let value = random_hex(5).expect("OS randomness");
        assert_eq!(value.len(), 10);
        assert!(value.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }

    #[test]
    fn reverse_proxy_cookie_can_be_marked_secure() {
        let mut headers = HeaderMap::new();
        set_auth_cookie(&mut headers, "token", true);
        let cookie = headers
            .get(header::SET_COOKIE)
            .and_then(|value| value.to_str().ok())
            .expect("set-cookie header");
        assert!(cookie.contains("Secure"));
    }
}
