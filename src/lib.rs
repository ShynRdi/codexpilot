use anyhow::{anyhow, bail, Context, Result};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{broadcast, mpsc, oneshot},
    time::{interval, timeout, MissedTickBehavior},
};
use tokio_tungstenite::{client_async, tungstenite::Message};

pub mod acp;
pub mod acp_runtime;
pub mod agent;
pub mod agents;
pub mod commands;
pub mod connection;
pub mod connection_setup;
pub mod connectivity;
pub mod platform;
pub mod session_events;
pub mod telemetry;
pub mod transport;
pub mod turn_coordinator;
pub mod universal;

const DEADLINE: Duration = Duration::from_secs(30);
const MAX_PAGE_COUNT: usize = 1_000;
const MAX_PAGE_ITEMS: usize = 100_000;
pub const CODEX_PROTOCOL_VERSION: &str = "0.173.0";

struct Request {
    method: String,
    params: Value,
    reply: oneshot::Sender<Result<Value>>,
}

#[derive(Clone, Debug)]
struct PendingApproval {
    request_id: Value,
    method: String,
    thread_id: String,
    turn_id: Option<String>,
    params: Value,
    available_decisions: Vec<String>,
    respondable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalDecision {
    Accept,
    Decline,
    Cancel,
}

impl ApprovalDecision {
    fn as_str(self) -> &'static str {
        match self {
            Self::Accept => "accept",
            Self::Decline => "decline",
            Self::Cancel => "cancel",
        }
    }
}

enum Command {
    Rpc(Request),
    ServerResponse {
        request_id: Value,
        result: Value,
        reply: oneshot::Sender<Result<()>>,
    },
    Shutdown(oneshot::Sender<Result<()>>),
}

#[derive(Default)]
struct RuntimeState {
    connected: bool,
    active_turns: HashMap<String, String>,
    pending_approvals: HashMap<String, PendingApproval>,
    resuming: BTreeSet<String>,
}

#[derive(Clone)]
pub struct Client {
    tx: mpsc::Sender<Command>,
    events: broadcast::Sender<Value>,
    state: Arc<Mutex<RuntimeState>>,
}

impl Client {
    pub async fn connect(path: &Path) -> Result<Self> {
        let stream = timeout(DEADLINE, transport::connect(path)).await??;
        let (mut ws, _) = timeout(DEADLINE, client_async("ws://localhost/", stream)).await??;
        let (tx, mut rx) = mpsc::channel::<Command>(32);
        let (events, _) = broadcast::channel::<Value>(1024);
        let event_tx = events.clone();
        let state = Arc::new(Mutex::new(RuntimeState {
            connected: true,
            ..RuntimeState::default()
        }));
        let actor_state = Arc::clone(&state);

        tokio::spawn(async move {
            let mut pending = HashMap::<u64, oneshot::Sender<Result<Value>>>::new();
            let mut next_id = 1u64;
            let mut cleanup = interval(Duration::from_secs(1));
            cleanup.set_missed_tick_behavior(MissedTickBehavior::Delay);
            let disconnect_reason = loop {
                tokio::select! {
                    command = rx.recv() => {
                        match command {
                            Some(Command::Rpc(req)) => {
                                if req.reply.is_closed() {
                                    continue;
                                }
                                pending.retain(|_, sender| !sender.is_closed());
                                let id = next_id;
                                next_id = next_id.checked_add(1).unwrap_or(1);
                                let is_notification = req.method == "initialized";
                                let mut message = json!({
                                    "method": req.method,
                                    "params": req.params,
                                });
                                if !is_notification {
                                    message["id"] = json!(id);
                                }
                                let encoded = match acp::encode(&message) {
                                    Ok(value) => value,
                                    Err(error) => {
                                        let _ = req.reply.send(Err(error));
                                        continue;
                                    }
                                };
                                if let Err(error) = ws.send(Message::Text(encoded.into())).await {
                                    let _ = req.reply.send(Err(anyhow!("transport write failed: {error}")));
                                    break "transport write failed";
                                }
                                if is_notification {
                                    let _ = req.reply.send(Ok(Value::Null));
                                } else {
                                    pending.insert(id, req.reply);
                                }
                            }
                            Some(Command::ServerResponse { request_id, result, reply }) => {
                                let message = json!({"id": request_id, "result": result});
                                let encoded = match acp::encode(&message) {
                                    Ok(value) => value,
                                    Err(error) => {
                                        let _ = reply.send(Err(error));
                                        continue;
                                    }
                                };
                                if let Err(error) = ws.send(Message::Text(encoded.into())).await {
                                    let _ = reply.send(Err(anyhow!("approval response write failed: {error}")));
                                    break "transport write failed while answering approval";
                                }
                                let _ = reply.send(Ok(()));
                            }
                            Some(Command::Shutdown(reply)) => {
                                let result = timeout(DEADLINE, ws.close(None))
                                    .await
                                    .map_err(|_| anyhow!("transport close timed out"))
                                    .and_then(|result| result.map_err(|error| anyhow!("transport close failed: {error}")));
                                let _ = reply.send(result);
                                break "client disconnect";
                            }
                            None => {
                                let _ = timeout(DEADLINE, ws.close(None)).await;
                                break "client dropped";
                            }
                        }
                    }
                    item = ws.next() => {
                        match item {
                            Some(Ok(Message::Text(raw))) => {
                                match parse_incoming(raw.as_str()) {
                                    Ok(message) => {
                                        observe_message(&actor_state, &message);
                                        if message.get("method").is_some() {
                                            if let Some(approval) = approval_from_request(&message) {
                                                remember_approval(&actor_state, approval.clone());
                                                let _ = event_tx.send(approval_event(&approval));
                                            } else {
                                                // Unsupported server requests are surfaced but never answered automatically.
                                                let _ = event_tx.send(message);
                                            }
                                        } else if let Some(id) = message.get("id") {
                                            if let Some(id) = id.as_u64() {
                                                if let Some(reply) = pending.remove(&id) {
                                                    let result = response_result(&message);
                                                    let _ = reply.send(result);
                                                } else {
                                                    let _ = event_tx.send(json!({
                                                        "method": "pilot/unmatched-response",
                                                        "params": {"id": id}
                                                    }));
                                                }
                                            } else {
                                                let _ = event_tx.send(json!({
                                                    "method": "pilot/unmatched-response",
                                                    "params": {"id": id}
                                                }));
                                            }
                                        }
                                    }
                                    Err(error) => {
                                        let _ = event_tx.send(json!({
                                            "method": "pilot/protocol-error",
                                            "params": {"message": error.to_string()}
                                        }));
                                        break "malformed server message";
                                    }
                                }
                            }
                            Some(Ok(Message::Ping(payload))) => {
                                if ws.send(Message::Pong(payload)).await.is_err() {
                                    break "transport pong failed";
                                }
                            }
                            Some(Ok(Message::Close(_))) => {
                                break "server closed connection";
                            }
                            Some(Ok(Message::Binary(_))) => {
                                let _ = event_tx.send(json!({
                                    "method": "pilot/protocol-error",
                                    "params": {"message": "binary WebSocket messages are unsupported"}
                                }));
                                break "unsupported binary message";
                            }
                            Some(Ok(Message::Frame(_))) => {}
                            Some(Ok(Message::Pong(_))) => {}
                            Some(Err(_)) | None => {
                                break "transport read failed";
                            }
                        }
                    }
                    _ = cleanup.tick() => {
                        pending.retain(|_, sender| !sender.is_closed());
                    }
                }
            };

            for (_, reply) in pending {
                let _ = reply.send(Err(anyhow!(
                    "connection lost; request outcome may be unknown; do not automatically retry mutations"
                )));
            }
            if let Ok(mut runtime) = actor_state.lock() {
                runtime.connected = false;
                runtime.active_turns.clear();
                runtime.pending_approvals.clear();
            }
            let _ = event_tx.send(json!({
                "method": "pilot/disconnected",
                "params": {"reason": disconnect_reason}
            }));
        });

        let client = Self { tx, events, state };
        client
            .rpc(
                "initialize",
                json!({
                    "clientInfo": {
                        "name": "codexpilot",
                        "title": "CodexPilot",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            )
            .await?;
        client.rpc("initialized", json!({})).await?;
        Ok(client)
    }

    async fn rpc(&self, method: &str, params: Value) -> Result<Value> {
        let (reply, response) = oneshot::channel();
        timeout(
            DEADLINE,
            self.tx.send(Command::Rpc(Request {
                method: method.to_owned(),
                params,
                reply,
            })),
        )
        .await
        .context("request enqueue timed out")?
        .map_err(|_| anyhow!("connection closed"))?;
        timeout(DEADLINE, response)
            .await
            .context("RPC timed out; outcome unknown, do not automatically retry")?
            .context("connection closed")?
    }

    pub async fn disconnect(&self) -> Result<()> {
        let (reply, response) = oneshot::channel();
        timeout(DEADLINE, self.tx.send(Command::Shutdown(reply)))
            .await
            .context("disconnect enqueue timed out")?
            .map_err(|_| anyhow!("connection already closed"))?;
        timeout(DEADLINE, response)
            .await
            .context("disconnect timed out")?
            .context("connection already closed")??;
        Ok(())
    }

    pub fn events(&self) -> broadcast::Receiver<Value> {
        self.events.subscribe()
    }

    pub fn pending_approvals(&self, thread_id: &str) -> Vec<Value> {
        self.state
            .lock()
            .map(|state| {
                state
                    .pending_approvals
                    .values()
                    .filter(|approval| approval.thread_id == thread_id)
                    .map(approval_event)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn all_pending_approvals(&self) -> Vec<Value> {
        self.state
            .lock()
            .map(|state| {
                state
                    .pending_approvals
                    .values()
                    .map(approval_event)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub async fn respond_approval(
        &self,
        request_id: Value,
        thread_id: &str,
        turn_id: &str,
        decision: ApprovalDecision,
    ) -> Result<()> {
        validate_identifier(thread_id, "thread")?;
        validate_identifier(turn_id, "turn")?;
        let key = canonical_request_id(&request_id)?;
        let approval = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| anyhow!("approval state unavailable"))?;
            let approval = state
                .pending_approvals
                .get(&key)
                .cloned()
                .context("approval is stale or already answered")?;
            if approval.thread_id != thread_id || approval.turn_id.as_deref() != Some(turn_id) {
                bail!("approval identity mismatch");
            }
            if !approval.respondable {
                bail!("this native request is display-only and must be answered by its owning Codex client");
            }
            let selected = decision.as_str();
            if !approval.available_decisions.is_empty()
                && !approval
                    .available_decisions
                    .iter()
                    .any(|item| item == selected)
            {
                bail!("decision is not offered by the native request");
            }
            state.pending_approvals.remove(&key);
            approval
        };
        let (reply, response) = oneshot::channel();
        timeout(
            DEADLINE,
            self.tx.send(Command::ServerResponse {
                request_id: approval.request_id,
                result: json!({"decision": decision.as_str()}),
                reply,
            }),
        )
        .await
        .context("approval response enqueue timed out")?
        .map_err(|_| anyhow!("connection closed; approval outcome is unknown"))?;
        timeout(DEADLINE, response)
            .await
            .context("approval response timed out; outcome is unknown")?
            .context("connection closed; approval outcome is unknown")??;
        Ok(())
    }

    pub fn is_connected(&self) -> bool {
        self.state
            .lock()
            .map(|state| state.connected)
            .unwrap_or(false)
    }

    fn active_turn(&self, thread_id: &str) -> Option<String> {
        self.state
            .lock()
            .ok()
            .and_then(|state| state.active_turns.get(thread_id).cloned())
    }

    async fn pages(&self, method: &str, mut params: Value) -> Result<Vec<Value>> {
        if !params.is_object() {
            bail!("pagination parameters must be an object");
        }
        let mut data = Vec::new();
        let mut seen = BTreeSet::new();
        for _ in 0..MAX_PAGE_COUNT {
            let page = self.rpc(method, params.clone()).await?;
            let page_data = page
                .get("data")
                .and_then(Value::as_array)
                .context("missing page data")?;
            data.extend(page_data.iter().cloned());
            if data.len() > MAX_PAGE_ITEMS {
                bail!("pagination safety item limit reached; results incomplete");
            }
            match page.get("nextCursor") {
                None | Some(Value::Null) => return Ok(data),
                Some(Value::String(cursor))
                    if !cursor.is_empty() && seen.insert(cursor.clone()) =>
                {
                    params["cursor"] = json!(cursor);
                }
                _ => bail!("invalid or repeating page cursor"),
            }
        }
        bail!("pagination safety limit reached; results incomplete")
    }

    pub async fn loaded(&self) -> Result<BTreeSet<String>> {
        let values = self.pages("thread/loaded/list", json!({})).await?;
        values
            .into_iter()
            .map(|value| {
                let id = value.as_str().context("invalid loaded thread id")?;
                validate_identifier(id, "thread")?;
                Ok(id.to_owned())
            })
            .collect()
    }

    pub async fn read(&self, id: &str) -> Result<Value> {
        validate_identifier(id, "thread")?;
        let result = self
            .rpc(
                "thread/read",
                json!({"threadId": id, "includeTurns": false}),
            )
            .await?;
        let thread = result
            .get("thread")
            .filter(|value| value.is_object())
            .cloned()
            .context("response missing thread")?;
        if thread.get("id").and_then(Value::as_str) != Some(id) {
            bail!("thread identity mismatch");
        }
        Ok(thread)
    }

    pub async fn sessions(&self) -> Result<Value> {
        let loaded_before = self.loaded().await?;
        let stored = self
            .pages(
                "thread/list",
                json!({
                    "limit": 100,
                    "modelProviders": [],
                    "sourceKinds": ["cli", "vscode", "exec", "appServer", "subAgent", "subAgentReview", "subAgentCompact", "subAgentThreadSpawn", "subAgentOther", "unknown"],
                    "useStateDbOnly": true
                }),
            )
            .await?;
        let loaded_after = self.loaded().await?;
        let mut loaded = loaded_before.clone();
        loaded.extend(loaded_after.iter().cloned());
        let mut sessions = BTreeMap::new();
        for value in stored {
            let id = value
                .get("id")
                .and_then(Value::as_str)
                .context("stored session missing thread id")?;
            validate_identifier(id, "thread")?;
            sessions.insert(id.to_owned(), value);
        }
        let mut unresolved = Vec::new();
        for id in &loaded {
            if !sessions.contains_key(id) {
                match self.read(id).await {
                    Ok(value) => {
                        sessions.insert(id.clone(), value);
                    }
                    Err(_) => {
                        unresolved.push(id.clone());
                        sessions.insert(
                            id.clone(),
                            json!({
                                "id": id,
                                "status": {"type": "unknown"}
                            }),
                        );
                    }
                }
            }
        }
        Ok(json!({
            "workspaces": group_sessions(sessions.into_values().collect(), &loaded),
            "unresolvedLoadedIds": unresolved,
            "snapshotMayRace": loaded_before != loaded_after
        }))
    }

    pub async fn history(&self, id: &str) -> Result<Vec<Value>> {
        validate_identifier(id, "thread")?;
        self.pages(
            "thread/turns/list",
            json!({"threadId": id, "limit": 50, "itemsView": "full", "sortDirection": "desc"}),
        )
        .await
    }

    pub async fn start_thread(&self, cwd: Option<&Path>) -> Result<Value> {
        let params = cwd
            .map(|path| json!({"cwd": path.to_string_lossy()}))
            .unwrap_or_else(|| json!({}));
        self.start_thread_with_params(params).await
    }

    async fn start_thread_with_params(&self, params: Value) -> Result<Value> {
        let result = self.rpc("thread/start", params).await?;
        let thread = result
            .get("thread")
            .filter(|value| value.is_object())
            .cloned()
            .context("thread/start response missing thread")?;
        let id = thread
            .get("id")
            .and_then(Value::as_str)
            .context("thread/start response missing thread id")?;
        validate_identifier(id, "thread")?;
        Ok(thread)
    }

    pub async fn attach_loaded(&self, id: &str) -> Result<Value> {
        validate_identifier(id, "thread")?;
        if !self.loaded().await?.contains(id) {
            bail!("not loaded on this daemon; refusing automatic resume");
        }
        self.resume_thread(id).await
    }

    pub async fn resume_thread(&self, id: &str) -> Result<Value> {
        validate_identifier(id, "thread")?;
        {
            let mut state = self
                .state
                .lock()
                .map_err(|_| anyhow!("resume state unavailable"))?;
            if !state.resuming.insert(id.to_owned()) {
                bail!("resume is already in progress for this thread");
            }
        }
        let result = self
            .rpc(
                "thread/resume",
                json!({"threadId": id, "excludeTurns": true}),
            )
            .await;
        if let Ok(mut state) = self.state.lock() {
            state.resuming.remove(id);
        }
        let result = result?;
        let thread = result
            .get("thread")
            .filter(|value| value.is_object())
            .cloned()
            .context("thread/resume response missing thread")?;
        if thread.get("id").and_then(Value::as_str) != Some(id) {
            bail!("attach identity mismatch");
        }
        if !self.loaded().await?.contains(id) {
            bail!(
                "resume returned the exact thread but it is not loaded; reconcile before retrying"
            );
        }
        Ok(thread)
    }

    /// Explicitly unload this client from a loaded thread. This observer
    /// operation never terminates the native session.
    pub async fn unsubscribe_thread(&self, id: &str) -> Result<Value> {
        validate_identifier(id, "thread")?;
        self.require_loaded(id).await?;
        self.rpc("thread/unsubscribe", json!({"threadId": id}))
            .await
    }

    pub async fn archive_thread(&self, id: &str) -> Result<()> {
        validate_identifier(id, "thread")?;
        self.rpc("thread/archive", json!({"threadId": id}))
            .await
            .map(|_| ())
    }

    pub async fn compact_thread(&self, id: &str) -> Result<Value> {
        validate_identifier(id, "thread")?;
        self.require_loaded(id).await?;
        self.rpc("thread/compact/start", json!({"threadId": id}))
            .await
    }

    pub async fn set_thread_name(&self, id: &str, name: &str) -> Result<Value> {
        validate_identifier(id, "thread")?;
        if name.trim().is_empty() || name.len() > 200 {
            bail!("session name must contain 1–200 bytes");
        }
        self.require_loaded(id).await?;
        self.rpc(
            "thread/name/set",
            json!({"threadId": id, "name": name.trim()}),
        )
        .await
    }

    pub async fn fork_thread(&self, id: &str) -> Result<Value> {
        validate_identifier(id, "thread")?;
        self.require_loaded(id).await?;
        let result = self
            .rpc(
                "thread/fork",
                json!({
                    "threadId": id,
                    "excludeTurns": true,
                    "ephemeral": false,
                    "attachToSource": false
                }),
            )
            .await?;
        if let Some(returned) = result["thread"]["id"].as_str() {
            validate_identifier(returned, "forked thread")?;
        }
        Ok(result)
    }

    pub async fn thread_settings(&self, id: &str, patch: Value) -> Result<Value> {
        validate_identifier(id, "thread")?;
        if !patch.is_object() {
            bail!("thread settings must be an object");
        }
        self.require_loaded(id).await?;
        let mut params = patch;
        params["threadId"] = json!(id);
        self.rpc("thread/settings/update", params).await
    }

    pub async fn turn_settings(&self, id: &str, turn: &str, patch: Value) -> Result<Value> {
        validate_identifier(id, "thread")?;
        validate_identifier(turn, "turn")?;
        if !patch.is_object() {
            bail!("turn settings must be an object");
        }
        self.require_active_turn(id, turn).await?;
        let mut params = patch;
        params["threadId"] = json!(id);
        params["turnId"] = json!(turn);
        self.rpc("turn/settings/update", params).await
    }

    pub async fn goal_get(&self, id: &str) -> Result<Value> {
        validate_identifier(id, "thread")?;
        self.rpc("thread/goal/get", json!({"threadId": id})).await
    }

    pub async fn goal_set(&self, id: &str, params: Value) -> Result<Value> {
        validate_identifier(id, "thread")?;
        if !params.is_object() {
            bail!("goal parameters must be an object");
        }
        self.require_loaded(id).await?;
        let mut params = params;
        params["threadId"] = json!(id);
        params["origin"] = json!("user");
        self.rpc("thread/goal/set", params).await
    }

    pub async fn goal_clear(&self, id: &str) -> Result<Value> {
        validate_identifier(id, "thread")?;
        self.require_loaded(id).await?;
        self.rpc(
            "thread/goal/clear",
            json!({"threadId": id, "origin": "user"}),
        )
        .await
    }

    pub async fn review_start(&self, id: &str, target: Value) -> Result<Value> {
        validate_identifier(id, "thread")?;
        if !target.is_object() {
            bail!("review target must be an object");
        }
        self.require_loaded(id).await?;
        self.rpc(
            "review/start",
            json!({"threadId": id, "target": target, "delivery": "inline"}),
        )
        .await
    }

    pub async fn model_list(&self) -> Result<Value> {
        self.pages("model/list", json!({"limit": 100}))
            .await
            .map(|data| json!({"data": data}))
    }

    pub async fn account_usage(&self, thread_id: Option<&str>) -> Result<Value> {
        if let Some(thread_id) = thread_id {
            validate_identifier(thread_id, "thread")?;
        }
        self.rpc(
            "account/usage/read",
            thread_id.map_or(Value::Null, |id| json!({"threadId": id})),
        )
        .await
    }

    pub async fn account_rate_limits(&self) -> Result<Value> {
        self.rpc("account/rateLimits/read", Value::Null).await
    }

    pub async fn skills_list(&self, cwd: &Path) -> Result<Value> {
        let cwd = cwd.to_str().context("workspace path is not valid UTF-8")?;
        self.rpc("skills/list", json!({"cwds": [cwd], "forceReload": false}))
            .await
    }

    pub async fn mcp_status(&self, thread_id: Option<&str>) -> Result<Value> {
        if let Some(thread_id) = thread_id {
            validate_identifier(thread_id, "thread")?;
        }
        self.rpc(
            "mcpServerStatus/list",
            thread_id.map_or_else(|| json!({}), |id| json!({"threadId": id})),
        )
        .await
    }

    pub async fn start_turn(&self, id: &str, text: &str) -> Result<Value> {
        self.start_turn_with_inputs(id, text, Vec::new()).await
    }

    pub async fn start_turn_with_inputs(
        &self,
        id: &str,
        text: &str,
        extra_inputs: Vec<Value>,
    ) -> Result<Value> {
        validate_identifier(id, "thread")?;
        validate_prompt(text)?;
        if !self.loaded().await?.contains(id) || self.read(id).await?["status"]["type"] != "idle" {
            bail!("thread must be loaded and idle; use explicit steer for an active turn");
        }
        let mut input = vec![json!({"type": "text", "text": text})];
        input.extend(extra_inputs);
        let result = self
            .rpc("turn/start", json!({"threadId": id, "input": input}))
            .await?;
        let turn_id = result["turn"]["id"]
            .as_str()
            .context("turn/start response missing active turn id")?;
        validate_identifier(turn_id, "turn")?;
        self.set_active_turn(id, turn_id);
        Ok(result)
    }

    pub async fn fs_read_directory(&self, path: &Path) -> Result<Value> {
        let path = path.to_str().context("workspace path is not valid UTF-8")?;
        if !Path::new(path).is_absolute() {
            bail!("filesystem path must be absolute");
        }
        self.rpc("fs/readDirectory", json!({"path": path})).await
    }

    pub async fn fs_read_file(&self, path: &Path) -> Result<Value> {
        let path = path.to_str().context("workspace path is not valid UTF-8")?;
        if !Path::new(path).is_absolute() {
            bail!("filesystem path must be absolute");
        }
        self.rpc("fs/readFile", json!({"path": path})).await
    }

    pub async fn fs_get_metadata(&self, path: &Path) -> Result<Value> {
        let path = path.to_str().context("workspace path is not valid UTF-8")?;
        if !Path::new(path).is_absolute() {
            bail!("filesystem path must be absolute");
        }
        self.rpc("fs/getMetadata", json!({"path": path})).await
    }

    pub async fn steer(&self, id: &str, turn: &str, text: &str) -> Result<Value> {
        validate_identifier(id, "thread")?;
        validate_identifier(turn, "turn")?;
        validate_prompt(text)?;
        self.require_active_turn(id, turn).await?;
        let result = self
            .rpc(
                "turn/steer",
                json!({"threadId": id, "expectedTurnId": turn, "input": [{"type": "text", "text": text}]}),
            )
            .await?;
        if let Some(returned) = result.get("turnId").and_then(Value::as_str) {
            if returned != turn {
                bail!("steer response turn identity mismatch");
            }
        }
        Ok(result)
    }

    pub async fn interrupt(&self, id: &str, turn: &str) -> Result<Value> {
        validate_identifier(id, "thread")?;
        validate_identifier(turn, "turn")?;
        self.require_active_turn(id, turn).await?;
        self.rpc("turn/interrupt", json!({"threadId": id, "turnId": turn}))
            .await
    }

    async fn require_active_turn(&self, id: &str, turn: &str) -> Result<()> {
        if !self.is_connected() {
            bail!("daemon connection is not available; refusing mutation");
        }
        if !self.loaded().await?.contains(id) {
            bail!("thread is not loaded; refusing mutation");
        }
        match self.active_turn(id) {
            Some(active) if active == turn => Ok(()),
            Some(active) => bail!("stale turn id; active turn is {active}"),
            None => bail!("active turn id has not been observed; refusing mutation"),
        }
    }

    async fn require_loaded(&self, id: &str) -> Result<()> {
        if !self.is_connected() {
            bail!("daemon connection is not available; refusing mutation");
        }
        if !self.loaded().await?.contains(id) {
            bail!("thread is not loaded; refusing mutation");
        }
        Ok(())
    }

    fn set_active_turn(&self, thread_id: &str, turn_id: &str) {
        if let Ok(mut state) = self.state.lock() {
            state
                .active_turns
                .insert(thread_id.to_owned(), turn_id.to_owned());
        }
    }
}

fn parse_incoming(raw: &str) -> Result<Value> {
    acp::parse_frame(raw)
}

fn response_result(message: &Value) -> Result<Value> {
    if let Some(error) = message.get("error") {
        return Err(anyhow!("RPC rejected: {error}"));
    }
    message
        .get("result")
        .cloned()
        .context("response missing result")
}

fn canonical_request_id(id: &Value) -> Result<String> {
    if !id.is_string() && !id.is_u64() && !id.is_i64() {
        bail!("request id must be a string or integer");
    }
    if id.as_u64() == Some(0) {
        bail!("request id must be positive");
    }
    serde_json::to_string(id).context("request id could not be normalized")
}

fn approval_from_request(message: &Value) -> Option<PendingApproval> {
    let method = message.get("method")?.as_str()?;
    if !matches!(
        method,
        "item/commandExecution/requestApproval"
            | "item/fileChange/requestApproval"
            | "item/permissions/requestApproval"
    ) {
        return None;
    }
    let request_id = message.get("id")?.clone();
    canonical_request_id(&request_id).ok()?;
    let params = message.get("params")?.clone();
    let thread_id = params.get("threadId")?.as_str()?.to_owned();
    let turn_id = params.get("turnId")?.as_str()?.to_owned();
    validate_identifier(&thread_id, "thread").ok()?;
    validate_identifier(&turn_id, "turn").ok()?;
    let available_decisions = params
        .get("availableDecisions")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let approval = PendingApproval {
        request_id,
        method: method.to_owned(),
        thread_id,
        turn_id: Some(turn_id),
        params,
        available_decisions,
        respondable: method != "item/permissions/requestApproval",
    };
    Some(approval)
}

fn remember_approval(state: &Arc<Mutex<RuntimeState>>, approval: PendingApproval) {
    if let Ok(mut runtime) = state.lock() {
        if let Ok(key) = canonical_request_id(&approval.request_id) {
            runtime.pending_approvals.insert(key, approval);
        }
    }
}

fn approval_event(approval: &PendingApproval) -> Value {
    let params = &approval.params;
    json!({
        "method": "pilot/approval/request",
        "params": {
            "requestId": approval.request_id,
            "nativeMethod": approval.method,
            "threadId": approval.thread_id,
            "turnId": approval.turn_id,
            "itemId": params.get("itemId"),
            "command": params.get("command"),
            "cwd": params.get("cwd"),
            "reason": params.get("reason"),
            "kind": params.get("kind"),
            "grantRoot": params.get("grantRoot"),
            "additionalPermissions": params.get("additionalPermissions"),
            "permissions": params.get("permissions"),
            "availableDecisions": approval.available_decisions,
            "respondable": approval.respondable
        }
    })
}

fn observe_message(state: &Arc<Mutex<RuntimeState>>, message: &Value) {
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        return;
    };
    let params = &message["params"];
    let Some(thread_id) = event_thread_id(message) else {
        return;
    };
    let turn_id = event_turn_id(message);
    if let Ok(mut runtime) = state.lock() {
        match method {
            "turn/started" => {
                if let Some(turn_id) = turn_id {
                    runtime.active_turns.insert(thread_id, turn_id);
                }
            }
            "turn/completed" => {
                if let Some(current) = runtime.active_turns.get(&thread_id) {
                    if turn_id.as_deref() == Some(current.as_str()) {
                        runtime.active_turns.remove(&thread_id);
                    }
                }
            }
            "thread/status/changed" => {
                if matches!(
                    params["status"]["type"].as_str(),
                    Some("idle" | "notLoaded" | "systemError")
                ) {
                    runtime.active_turns.remove(&thread_id);
                }
            }
            _ => {}
        }
    }
}

fn event_thread_id(event: &Value) -> Option<String> {
    event["params"]["threadId"]
        .as_str()
        .or_else(|| event["params"]["thread"]["id"].as_str())
        .or_else(|| event["params"]["turn"]["threadId"].as_str())
        .map(str::to_owned)
}

fn event_turn_id(event: &Value) -> Option<String> {
    event["params"]["turn"]["id"]
        .as_str()
        .or_else(|| event["params"]["turnId"].as_str())
        .map(str::to_owned)
}

pub fn group_sessions(
    sessions: Vec<Value>,
    loaded: &BTreeSet<String>,
) -> BTreeMap<String, Vec<Value>> {
    let mut groups: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for thread in sessions {
        let cwd = thread["cwd"]
            .as_str()
            .filter(|value| !value.is_empty())
            .unwrap_or("(unknown workspace)")
            .to_owned();
        let is_loaded = thread["id"].as_str().is_some_and(|id| loaded.contains(id));
        groups.entry(cwd).or_default().push(json!({
            "loadedOnDaemon": is_loaded,
            "thread": thread
        }));
    }
    groups
}

fn validate_identifier(value: &str, label: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 256
        || value
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        bail!("{label} id is invalid");
    }
    Ok(())
}

fn validate_prompt(text: &str) -> Result<()> {
    if text.trim().is_empty() || text.len() > 65_536 {
        bail!("prompt must contain 1–65536 bytes");
    }
    Ok(())
}

pub fn is_server_request(event: &Value) -> bool {
    event.get("method").is_some() && event.get("id").is_some()
}

pub fn relevant_event(event: &Value, id: &str) -> bool {
    event["method"] == "pilot/disconnected" || event_thread_id(event).as_deref() == Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_directory_distinct_sessions() {
        let groups = group_sessions(
            vec![
                json!({"id":"a","cwd":"/work/p"}),
                json!({"id":"b","cwd":"/work/p"}),
            ],
            &BTreeSet::from(["b".to_string()]),
        );
        assert_eq!(groups["/work/p"].len(), 2);
        assert_eq!(groups["/work/p"][0]["loadedOnDaemon"], false);
        assert_eq!(groups["/work/p"][1]["loadedOnDaemon"], true);
    }

    #[test]
    fn missing_workspace_not_invented() {
        assert!(group_sessions(vec![json!({"id":"a"})], &BTreeSet::new())
            .contains_key("(unknown workspace)"));
    }

    #[test]
    fn no_blank_task() {
        assert!(validate_prompt("  ").is_err());
    }

    #[test]
    fn identifiers_reject_ambiguous_values() {
        assert!(validate_identifier("", "thread").is_err());
        assert!(validate_identifier("a b", "thread").is_err());
        assert!(validate_identifier("thread-1", "thread").is_ok());
    }

    #[test]
    fn malformed_responses_fail_closed() {
        assert!(parse_incoming(r#"{"id":1}"#).is_err());
        assert!(parse_incoming(r#"{"id":1,"result":{},"error":{}}"#).is_err());
        assert!(parse_incoming(r#"{"id":0,"result":{}}"#).is_err());
        assert!(parse_incoming(r#"{"id":1,"error":{"code":-32600}}"#).is_ok());
        assert!(parse_incoming(r#"{"id":"approval-1","result":{}}"#).is_ok());
    }

    #[test]
    fn events_are_isolated_by_exact_thread_identity() {
        assert!(!relevant_event(
            &json!({"method":"turn/started","params":{"threadId":"other"}}),
            "a"
        ));
        assert!(relevant_event(
            &json!({"method":"turn/started","params":{"thread":{"id":"a"}}}),
            "a"
        ));
    }

    #[test]
    fn approval_identity_preserves_native_string_id_and_thread_turn() {
        let request = json!({
            "id": "approval-1",
            "method": "item/commandExecution/requestApproval",
            "params": {
                "threadId": "thread-a",
                "turnId": "turn-a",
                "itemId": "item-a",
                "command": "printf safe",
                "availableDecisions": ["accept", "decline"]
            }
        });
        let approval = approval_from_request(&request).expect("valid approval request");
        assert_eq!(approval.request_id, json!("approval-1"));
        assert_eq!(approval.thread_id, "thread-a");
        assert_eq!(approval.turn_id.as_deref(), Some("turn-a"));
        assert!(approval.respondable);
        assert_eq!(
            approval_event(&approval)["params"]["requestId"],
            "approval-1"
        );
    }

    #[test]
    fn permission_requests_are_display_only() {
        let request = json!({
            "id": 7,
            "method": "item/permissions/requestApproval",
            "params": {"threadId": "thread-a", "turnId": "turn-a", "permissions": {}}
        });
        let approval = approval_from_request(&request).expect("valid permission request");
        assert!(!approval.respondable);
    }
}
