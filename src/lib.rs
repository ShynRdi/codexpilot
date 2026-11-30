use anyhow::{anyhow, bail, Context, Result};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::Path,
    time::Duration,
};
use tokio::{
    net::UnixStream,
    sync::{broadcast, mpsc, oneshot},
    time::timeout,
};
use tokio_tungstenite::{client_async, tungstenite::Message};

const DEADLINE: Duration = Duration::from_secs(30);
struct Request {
    method: String,
    params: Value,
    reply: oneshot::Sender<Result<Value>>,
}
#[derive(Clone)]
pub struct Client {
    tx: mpsc::Sender<Request>,
    events: broadcast::Sender<Value>,
}
impl Client {
    pub async fn connect(path: &Path) -> Result<Self> {
        let stream = timeout(DEADLINE, UnixStream::connect(path)).await??;
        let (mut ws, _) = timeout(DEADLINE, client_async("ws://localhost/", stream)).await??;
        let (tx, mut rx) = mpsc::channel::<Request>(32);
        let (events, _) = broadcast::channel::<Value>(1024);
        let event_tx = events.clone();
        tokio::spawn(async move {
            let mut pending = HashMap::<u64, oneshot::Sender<Result<Value>>>::new();
            let mut next = 1u64;
            loop {
                tokio::select! {
                    req = rx.recv() => {
                        let Some(req) = req else { break };
                        if req.reply.is_closed() { continue; }
                        pending.retain(|_, sender| !sender.is_closed());
                        let id = next; next += 1;
                        let mut msg = json!({"method": req.method, "params": req.params});
                        let notification = msg["method"] == "initialized";
                        if !notification { msg["id"] = json!(id); }
                        if let Err(e) = ws.send(Message::Text(msg.to_string().into())).await {
                            let _ = req.reply.send(Err(e.into())); break;
                        }
                        if notification { let _ = req.reply.send(Ok(Value::Null)); }
                        else { pending.insert(id, req.reply); }
                    }
                    item = ws.next() => {
                        match item {
                            Some(Ok(Message::Text(raw))) => {
                                let Ok(msg) = serde_json::from_str::<Value>(raw.as_str()) else { break };
                                if msg.get("method").is_some() {
                                    // Server requests (including approvals) are surfaced, never auto-approved.
                                    let _ = event_tx.send(msg);
                                } else if let Some(id) = msg.get("id").and_then(Value::as_u64) {
                                    if let Some(reply) = pending.remove(&id) {
                                        let result = if let Some(error) = msg.get("error") {
                                            Err(anyhow!("RPC rejected: {}", error))
                                        } else { msg.get("result").cloned().context("response missing result") };
                                        let _ = reply.send(result);
                                    }
                                }
                            }
                            Some(Ok(Message::Ping(_))) => { if ws.flush().await.is_err() { break; } }
                            Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                            _ => {}
                        }
                    }
                }
            }
            for (_, reply) in pending {
                let _ = reply.send(Err(anyhow!("connection lost; request outcome may be unknown; do not automatically retry mutations")));
            }
            let _ = event_tx.send(json!({"method":"pilot/disconnected"}));
        });
        let client = Self { tx, events };
        client.rpc("initialize", json!({"clientInfo":{"name":"codexpilot","title":"CodexPilot","version":env!("CARGO_PKG_VERSION")}})).await?;
        client.rpc("initialized", json!({})).await?;
        Ok(client)
    }
    async fn rpc(&self, method: &str, params: Value) -> Result<Value> {
        let (reply, response) = oneshot::channel();
        timeout(
            DEADLINE,
            self.tx.send(Request {
                method: method.into(),
                params,
                reply,
            }),
        )
        .await
        .context("request enqueue timed out")?
        .map_err(|_| anyhow!("connection closed"))?;
        timeout(DEADLINE, response)
            .await
            .context("RPC timed out; outcome unknown, do not automatically retry")?
            .context("connection closed")?
    }
    pub fn events(&self) -> broadcast::Receiver<Value> {
        self.events.subscribe()
    }
    async fn pages(&self, method: &str, mut params: Value) -> Result<Vec<Value>> {
        let mut data = Vec::new();
        let mut seen = BTreeSet::new();
        for _ in 0..1000 {
            let page = self.rpc(method, params.clone()).await?;
            data.extend(
                page["data"]
                    .as_array()
                    .context("missing page data")?
                    .iter()
                    .cloned(),
            );
            match page.get("nextCursor") {
                None | Some(Value::Null) => return Ok(data),
                Some(Value::String(cursor))
                    if !cursor.is_empty() && seen.insert(cursor.clone()) =>
                {
                    params["cursor"] = json!(cursor)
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
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .context("invalid loaded thread id")
            })
            .collect()
    }
    pub async fn read(&self, id: &str) -> Result<Value> {
        let result = self
            .rpc("thread/read", json!({"threadId":id,"includeTurns":false}))
            .await?;
        let thread = result["thread"].clone();
        if thread["id"].as_str() != Some(id) {
            bail!("thread identity mismatch");
        }
        Ok(thread)
    }
    pub async fn sessions(&self) -> Result<Value> {
        let loaded = self.loaded().await?;
        let stored = self.pages("thread/list", json!({"limit":100,"modelProviders":[],"sourceKinds":["cli","vscode","exec","appServer","subAgent","subAgentReview","subAgentCompact","subAgentThreadSpawn","subAgentOther","unknown"],"useStateDbOnly":true})).await?;
        let mut sessions = BTreeMap::new();
        for v in stored {
            let id = v["id"].as_str().context("missing thread id")?.to_owned();
            sessions.insert(id, v);
        }
        let mut warnings = Vec::new();
        for id in &loaded {
            if !sessions.contains_key(id) {
                match self.read(id).await {
                    Ok(v) => {
                        sessions.insert(id.clone(), v);
                    }
                    Err(_) => {
                        warnings.push(id.clone());
                        sessions.insert(id.clone(), json!({"id":id,"status":{"type":"unknown"}}));
                    }
                }
            }
        }
        Ok(
            json!({"workspaces":group_sessions(sessions.into_values().collect(), &loaded),"unresolvedLoadedIds":warnings,"snapshotMayRace":true}),
        )
    }
    pub async fn history(&self, id: &str) -> Result<Vec<Value>> {
        self.pages(
            "thread/turns/list",
            json!({"threadId":id,"limit":50,"itemsView":"full","sortDirection":"desc"}),
        )
        .await
    }
    pub async fn attach_loaded(&self, id: &str) -> Result<Value> {
        if !self.loaded().await?.contains(id) {
            bail!("not loaded on this daemon; refusing automatic resume");
        }
        let result = self
            .rpc("thread/resume", json!({"threadId":id,"excludeTurns":true}))
            .await?;
        if result["thread"]["id"].as_str() != Some(id) {
            bail!("attach identity mismatch");
        }
        Ok(result["thread"].clone())
    }
    pub async fn start_turn(&self, id: &str, text: &str) -> Result<Value> {
        validate_prompt(text)?;
        if !self.loaded().await?.contains(id) || self.read(id).await?["status"]["type"] != "idle" {
            bail!("thread must be loaded and idle; use explicit steer for an active turn");
        }
        self.rpc(
            "turn/start",
            json!({"threadId":id,"input":[{"type":"text","text":text}]}),
        )
        .await
    }
    pub async fn steer(&self, id: &str, turn: &str, text: &str) -> Result<Value> {
        validate_prompt(text)?;
        self.rpc(
            "turn/steer",
            json!({"threadId":id,"expectedTurnId":turn,"input":[{"type":"text","text":text}]}),
        )
        .await
    }
    pub async fn interrupt(&self, id: &str, turn: &str) -> Result<Value> {
        self.rpc("turn/interrupt", json!({"threadId":id,"turnId":turn}))
            .await
    }
}
pub fn group_sessions(
    sessions: Vec<Value>,
    loaded: &BTreeSet<String>,
) -> BTreeMap<String, Vec<Value>> {
    let mut groups: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for thread in sessions {
        let cwd = thread["cwd"]
            .as_str()
            .filter(|v| !v.is_empty())
            .unwrap_or("(unknown workspace)")
            .to_owned();
        let is_loaded = thread["id"].as_str().is_some_and(|id| loaded.contains(id));
        groups
            .entry(cwd)
            .or_default()
            .push(json!({"loadedOnDaemon":is_loaded,"thread":thread}));
    }
    groups
}
fn validate_prompt(text: &str) -> Result<()> {
    if text.trim().is_empty() || text.len() > 65536 {
        bail!("prompt must contain 1–65536 bytes");
    }
    Ok(())
}
pub fn relevant_event(event: &Value, id: &str) -> bool {
    if event["method"] == "pilot/disconnected" {
        return true;
    }
    let p = &event["params"];
    p["threadId"].as_str() == Some(id) || p["thread"]["id"].as_str() == Some(id)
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
    fn events_isolated() {
        assert!(!relevant_event(
            &json!({"params":{"threadId":"other"}}),
            "a"
        ));
    }
}
