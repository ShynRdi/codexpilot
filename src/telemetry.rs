use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsageBreakdown {
    pub cache_write_input_tokens: i64,
    pub cached_input_tokens: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub reasoning_output_tokens: i64,
    pub total_tokens: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ThreadTokenUsage {
    pub last: TokenUsageBreakdown,
    pub model_context_window: Option<i64>,
    pub total: TokenUsageBreakdown,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct TokenUsageNotification {
    thread_id: String,
    turn_id: String,
    token_usage: ThreadTokenUsage,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitWindow {
    pub resets_at: Option<i64>,
    pub used_percent: i64,
    pub window_duration_mins: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitSnapshot {
    pub credits: Option<Value>,
    pub individual_limit: Option<Value>,
    pub limit_id: Option<String>,
    pub limit_name: Option<String>,
    pub normal_model_slug: Option<String>,
    pub plan_type: Option<String>,
    pub primary: Option<RateLimitWindow>,
    pub rate_limit_reached_type: Option<String>,
    pub secondary: Option<RateLimitWindow>,
    pub spend_control_reached: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitResponse {
    pub account_id: Option<String>,
    pub ordinary_usage_allowed: Option<bool>,
    pub rate_limits: Option<RateLimitSnapshot>,
    pub rate_limits_by_limit_id: Option<BTreeMap<String, RateLimitSnapshot>>,
    pub rate_limit_upsell: Option<Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DailyUsageBucket {
    pub start_date: String,
    pub tokens: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AccountUsageSummary {
    pub current_streak_days: Option<i64>,
    pub lifetime_tokens: Option<i64>,
    pub longest_running_turn_sec: Option<i64>,
    pub longest_streak_days: Option<i64>,
    pub peak_daily_tokens: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AccountUsageResponse {
    pub daily_usage_buckets: Option<Vec<DailyUsageBucket>>,
    pub summary: AccountUsageSummary,
    pub thread_usage: Option<Value>,
}

pub struct TelemetryStore {
    path: PathBuf,
    connection: Mutex<Connection>,
    active_account_id: Mutex<Option<String>>,
}

impl TelemetryStore {
    pub fn open(path: PathBuf) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let connection = Connection::open(&path)
            .with_context(|| format!("open telemetry database {}", path.display()))?;
        #[cfg(unix)]
        if let Ok(metadata) = fs::metadata(&path) {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = metadata.permissions();
            permissions.set_mode(0o600);
            fs::set_permissions(&path, permissions)?;
        }
        let store = Self {
            path,
            connection: Mutex::new(connection),
            active_account_id: Mutex::new(None),
        };
        store.migrate()?;
        Ok(store)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn set_account_id(&self, account_id: Option<&str>) -> Result<()> {
        let mut current = self
            .active_account_id
            .lock()
            .map_err(|_| anyhow::anyhow!("telemetry account lock poisoned"))?;
        *current = account_id.map(str::to_owned);
        Ok(())
    }

    fn current_account_id(&self) -> Result<Option<String>> {
        self.active_account_id
            .lock()
            .map(|value| value.clone())
            .map_err(|_| anyhow::anyhow!("telemetry account lock poisoned"))
    }

    fn migrate(&self) -> Result<()> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("telemetry database lock poisoned"))?;
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (version INTEGER PRIMARY KEY NOT NULL);
             INSERT OR IGNORE INTO schema_migrations(version) VALUES (1);
             CREATE TABLE IF NOT EXISTS session_metadata (
               thread_id TEXT PRIMARY KEY NOT NULL, workspace_name TEXT, model TEXT, observed_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS usage_observations (
               source_id TEXT PRIMARY KEY NOT NULL, observed_at INTEGER NOT NULL, account_id TEXT,
               thread_id TEXT NOT NULL, turn_id TEXT NOT NULL, model TEXT, reasoning_effort TEXT,
               total_tokens INTEGER NOT NULL, cache_write_input_tokens INTEGER NOT NULL DEFAULT 0,
               input_tokens INTEGER NOT NULL, cached_input_tokens INTEGER NOT NULL,
               output_tokens INTEGER NOT NULL, reasoning_output_tokens INTEGER NOT NULL, context_window INTEGER,
               source_kind TEXT NOT NULL, complete INTEGER NOT NULL DEFAULT 1
             );
             CREATE INDEX IF NOT EXISTS usage_observed_at ON usage_observations(observed_at);
             CREATE INDEX IF NOT EXISTS usage_thread ON usage_observations(thread_id);
             CREATE TABLE IF NOT EXISTS daily_usage (
               account_id TEXT NOT NULL, start_date TEXT NOT NULL, tokens INTEGER NOT NULL,
               observed_at INTEGER NOT NULL, PRIMARY KEY(account_id, start_date)
             );
             CREATE TABLE IF NOT EXISTS rate_limit_snapshots (
               source_id TEXT PRIMARY KEY NOT NULL, observed_at INTEGER NOT NULL, account_id TEXT,
               limit_id TEXT, limit_name TEXT, plan_type TEXT, ordinary_usage_allowed INTEGER,
               primary_used_percent INTEGER, primary_duration_mins INTEGER, primary_resets_at INTEGER,
               secondary_used_percent INTEGER, secondary_duration_mins INTEGER, secondary_resets_at INTEGER
             );
             CREATE INDEX IF NOT EXISTS rate_observed_at ON rate_limit_snapshots(observed_at);
             CREATE TABLE IF NOT EXISTS activity_events (
               source_id TEXT PRIMARY KEY NOT NULL, observed_at INTEGER NOT NULL, account_id TEXT, method TEXT NOT NULL,
               thread_id TEXT, turn_id TEXT, outcome TEXT, duration_ms INTEGER
             );
             CREATE INDEX IF NOT EXISTS activity_observed_at ON activity_events(observed_at);",
        )?;
        let _ = connection.execute("ALTER TABLE activity_events ADD COLUMN account_id TEXT", []);
        let _ = connection.execute(
            "ALTER TABLE usage_observations ADD COLUMN cache_write_input_tokens INTEGER NOT NULL DEFAULT 0",
            [],
        );
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations(version) VALUES (2)",
            [],
        )?;
        Ok(())
    }

    pub fn record_sessions(&self, value: &Value) -> Result<()> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("telemetry database lock poisoned"))?;
        let observed_at = now();
        let Some(workspaces) = value.get("workspaces").and_then(Value::as_object) else {
            return Ok(());
        };
        for (cwd, entries) in workspaces {
            let workspace = cwd
                .split('/')
                .rfind(|part| !part.is_empty())
                .unwrap_or("Unknown workspace");
            let Some(entries) = entries.as_array() else {
                continue;
            };
            for entry in entries {
                let Some(thread_id) = entry
                    .get("thread")
                    .and_then(|thread| thread.get("id"))
                    .and_then(Value::as_str)
                else {
                    continue;
                };
                let model = entry
                    .get("thread")
                    .and_then(|thread| thread.get("model"))
                    .and_then(Value::as_str);
                connection.execute(
                    "INSERT INTO session_metadata(thread_id, workspace_name, model, observed_at) VALUES(?1, ?2, ?3, ?4)
                     ON CONFLICT(thread_id) DO UPDATE SET workspace_name=excluded.workspace_name, model=COALESCE(excluded.model, model), observed_at=excluded.observed_at",
                    params![thread_id, workspace, model, observed_at],
                )?;
            }
        }
        Ok(())
    }

    pub fn record_event(&self, event: &Value) -> Result<()> {
        let method = event
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let params = event.get("params").cloned().unwrap_or(Value::Null);
        match method {
            "thread/tokenUsage/updated" => {
                let notification: TokenUsageNotification = serde_json::from_value(params)?;
                self.record_turn_usage(
                    &notification.thread_id,
                    &notification.turn_id,
                    &notification.token_usage,
                    None,
                )?;
            }
            "turn/completed" | "turn/failed" | "turn/interrupted" => {
                let thread_id = params.get("threadId").and_then(Value::as_str).or_else(|| {
                    params
                        .get("turn")
                        .and_then(|turn| turn.get("threadId"))
                        .and_then(Value::as_str)
                });
                let turn_id = params.get("turnId").and_then(Value::as_str).or_else(|| {
                    params
                        .get("turn")
                        .and_then(|turn| turn.get("id"))
                        .and_then(Value::as_str)
                });
                if let Some(thread_id) = thread_id {
                    let source_id = format!(
                        "activity:{method}:{}:{}",
                        thread_id,
                        turn_id.unwrap_or("unknown")
                    );
                    let connection = self
                        .connection
                        .lock()
                        .map_err(|_| anyhow::anyhow!("telemetry database lock poisoned"))?;
                    let account_id = self.current_account_id()?;
                    connection.execute("INSERT OR IGNORE INTO activity_events(source_id, observed_at, account_id, method, thread_id, turn_id, outcome) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)", params![source_id, now(), account_id, method, thread_id, turn_id, method.strip_prefix("turn/").map(|value| value.strip_suffix('d').unwrap_or(value))])?;
                }
            }
            "account/rateLimits/updated" => {
                let snapshot: RateLimitSnapshot = serde_json::from_value(
                    params.get("rateLimits").cloned().unwrap_or(Value::Null),
                )?;
                self.record_rate_limit_snapshot(None, &snapshot)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn record_turn_usage(
        &self,
        thread_id: &str,
        turn_id: &str,
        usage: &ThreadTokenUsage,
        account_id: Option<&str>,
    ) -> Result<()> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("telemetry database lock poisoned"))?;
        let account_id = account_id.map(str::to_owned).or(self.current_account_id()?);
        let source_id = format!(
            "turn:{}:{thread_id}:{turn_id}",
            account_id.as_deref().unwrap_or("unknown")
        );
        let model = connection
            .query_row(
                "SELECT model FROM session_metadata WHERE thread_id=?1",
                params![thread_id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        let last = &usage.last;
        connection.execute(
            "INSERT INTO usage_observations(source_id, observed_at, account_id, thread_id, turn_id, model, total_tokens, cache_write_input_tokens, input_tokens, cached_input_tokens, output_tokens, reasoning_output_tokens, context_window, source_kind)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 'thread/tokenUsage/updated')
             ON CONFLICT(source_id) DO UPDATE SET
               total_tokens=CASE WHEN excluded.total_tokens > usage_observations.total_tokens THEN excluded.total_tokens ELSE usage_observations.total_tokens END,
               cache_write_input_tokens=CASE WHEN excluded.total_tokens > usage_observations.total_tokens THEN excluded.cache_write_input_tokens ELSE usage_observations.cache_write_input_tokens END,
               input_tokens=CASE WHEN excluded.total_tokens > usage_observations.total_tokens THEN excluded.input_tokens ELSE usage_observations.input_tokens END,
               cached_input_tokens=CASE WHEN excluded.total_tokens > usage_observations.total_tokens THEN excluded.cached_input_tokens ELSE usage_observations.cached_input_tokens END,
               output_tokens=CASE WHEN excluded.total_tokens > usage_observations.total_tokens THEN excluded.output_tokens ELSE usage_observations.output_tokens END,
               reasoning_output_tokens=CASE WHEN excluded.total_tokens > usage_observations.total_tokens THEN excluded.reasoning_output_tokens ELSE usage_observations.reasoning_output_tokens END,
               context_window=CASE WHEN excluded.total_tokens > usage_observations.total_tokens THEN excluded.context_window ELSE usage_observations.context_window END,
               complete=CASE WHEN excluded.total_tokens < usage_observations.total_tokens THEN 0 ELSE usage_observations.complete END",
            params![source_id, now(), account_id, thread_id, turn_id, model, last.total_tokens, last.cache_write_input_tokens, last.input_tokens, last.cached_input_tokens, last.output_tokens, last.reasoning_output_tokens, usage.model_context_window],
        )?;
        Ok(())
    }

    pub fn record_native_usage(&self, account_id: Option<&str>, value: &Value) -> Result<()> {
        if account_id.is_some() {
            self.set_account_id(account_id)?;
        }
        let response: AccountUsageResponse = serde_json::from_value(value.clone())?;
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("telemetry database lock poisoned"))?;
        for bucket in response.daily_usage_buckets.unwrap_or_default() {
            connection.execute(
                "INSERT INTO daily_usage(account_id, start_date, tokens, observed_at) VALUES(?1, ?2, ?3, ?4) ON CONFLICT(account_id, start_date) DO UPDATE SET tokens=MAX(tokens, excluded.tokens), observed_at=excluded.observed_at",
                params![account_id.unwrap_or("unknown"), bucket.start_date, bucket.tokens, now()],
            )?;
        }
        Ok(())
    }

    pub fn record_rate_limits(&self, response: &RateLimitResponse) -> Result<()> {
        self.set_account_id(response.account_id.as_deref())?;
        if let Some(snapshot) = response.rate_limits.as_ref() {
            self.record_rate_limit_snapshot(response.account_id.as_deref(), snapshot)?;
        }
        for (limit_id, snapshot) in response
            .rate_limits_by_limit_id
            .as_ref()
            .into_iter()
            .flat_map(|items| items.iter())
        {
            let mut snapshot = snapshot.clone();
            snapshot.limit_id = snapshot.limit_id.or_else(|| Some(limit_id.clone()));
            self.record_rate_limit_snapshot(response.account_id.as_deref(), &snapshot)?;
        }
        Ok(())
    }

    fn record_rate_limit_snapshot(
        &self,
        account_id: Option<&str>,
        snapshot: &RateLimitSnapshot,
    ) -> Result<()> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("telemetry database lock poisoned"))?;
        let observed_at = now();
        let source_id = format!(
            "rate:{}:{}:{}",
            account_id.unwrap_or("unknown"),
            snapshot.limit_id.as_deref().unwrap_or("unknown"),
            observed_at
        );
        connection.execute(
            "INSERT OR IGNORE INTO rate_limit_snapshots(source_id, observed_at, account_id, limit_id, limit_name, plan_type, primary_used_percent, primary_duration_mins, primary_resets_at, secondary_used_percent, secondary_duration_mins, secondary_resets_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![source_id, observed_at, account_id, snapshot.limit_id, snapshot.limit_name, snapshot.plan_type, snapshot.primary.as_ref().map(|window| window.used_percent), snapshot.primary.as_ref().and_then(|window| window.window_duration_mins), snapshot.primary.as_ref().and_then(|window| window.resets_at), snapshot.secondary.as_ref().map(|window| window.used_percent), snapshot.secondary.as_ref().and_then(|window| window.window_duration_mins), snapshot.secondary.as_ref().and_then(|window| window.resets_at)],
        )?;
        Ok(())
    }

    pub fn overview(&self, from: i64, to: i64) -> Result<Value> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("telemetry database lock poisoned"))?;
        let account_id = self.current_account_id()?;
        let totals = connection.query_row(
            "SELECT COALESCE(SUM(CASE WHEN complete = 1 THEN total_tokens ELSE 0 END),0), COALESCE(SUM(CASE WHEN complete = 1 THEN cache_write_input_tokens ELSE 0 END),0), COALESCE(SUM(CASE WHEN complete = 1 THEN input_tokens ELSE 0 END),0), COALESCE(SUM(CASE WHEN complete = 1 THEN cached_input_tokens ELSE 0 END),0), COALESCE(SUM(CASE WHEN complete = 1 THEN output_tokens ELSE 0 END),0), COALESCE(SUM(CASE WHEN complete = 1 THEN reasoning_output_tokens ELSE 0 END),0), COALESCE(SUM(CASE WHEN complete = 1 THEN 1 ELSE 0 END),0), COALESCE(SUM(CASE WHEN complete = 0 THEN 1 ELSE 0 END),0) FROM usage_observations WHERE observed_at >= ?1 AND observed_at < ?2 AND (?3 IS NULL OR account_id = ?3)",
            params![from, to, account_id.as_deref()], |row| Ok(json!({"totalTokens": row.get::<_, i64>(0)?, "cacheWriteInputTokens": row.get::<_, i64>(1)?, "inputTokens": row.get::<_, i64>(2)?, "cachedInputTokens": row.get::<_, i64>(3)?, "outputTokens": row.get::<_, i64>(4)?, "reasoningOutputTokens": row.get::<_, i64>(5)?, "turns": row.get::<_, i64>(6)?, "incompleteTurns": row.get::<_, i64>(7)?})),
        )?;
        let daily = rows_to_json(&connection, "SELECT substr(datetime(observed_at, 'unixepoch'), 1, 10), SUM(total_tokens), COUNT(*) FROM usage_observations WHERE observed_at >= ?1 AND observed_at < ?2 AND complete = 1 AND (?3 IS NULL OR account_id = ?3) GROUP BY 1 ORDER BY 1", from, to, account_id.as_deref(), |row| Ok(json!({"date": row.get::<_, String>(0)?, "tokens": row.get::<_, i64>(1)?, "turns": row.get::<_, i64>(2)?})))?;
        let by_model = rows_to_json(&connection, "SELECT COALESCE(model, 'Unknown'), SUM(total_tokens), COUNT(*) FROM usage_observations WHERE observed_at >= ?1 AND observed_at < ?2 AND complete = 1 AND (?3 IS NULL OR account_id = ?3) GROUP BY 1 ORDER BY 2 DESC", from, to, account_id.as_deref(), |row| Ok(json!({"model": row.get::<_, String>(0)?, "tokens": row.get::<_, i64>(1)?, "turns": row.get::<_, i64>(2)?})))?;
        let by_workspace = rows_to_json(&connection, "SELECT COALESCE(session_metadata.workspace_name, 'Unknown workspace'), SUM(usage_observations.total_tokens), COUNT(*) FROM usage_observations LEFT JOIN session_metadata ON session_metadata.thread_id=usage_observations.thread_id WHERE usage_observations.observed_at >= ?1 AND usage_observations.observed_at < ?2 AND usage_observations.complete = 1 AND (?3 IS NULL OR usage_observations.account_id = ?3) GROUP BY 1 ORDER BY 2 DESC", from, to, account_id.as_deref(), |row| Ok(json!({"workspace": row.get::<_, String>(0)?, "tokens": row.get::<_, i64>(1)?, "turns": row.get::<_, i64>(2)?})))?;
        let outcomes = rows_to_json(&connection, "SELECT method, COUNT(*) FROM activity_events WHERE observed_at >= ?1 AND observed_at < ?2 AND (?3 IS NULL OR account_id = ?3) GROUP BY method ORDER BY method", from, to, account_id.as_deref(), |row| Ok(json!({"event": row.get::<_, String>(0)?, "count": row.get::<_, i64>(1)?})))?;
        let collected_since: Option<i64> = connection
            .query_row(
                "SELECT MIN(observed_at) FROM usage_observations WHERE (?1 IS NULL OR account_id = ?1)",
                params![account_id.as_deref()],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        let incomplete_turns: i64 = connection.query_row(
            "SELECT COUNT(*) FROM usage_observations WHERE complete = 0 AND observed_at >= ?1 AND observed_at < ?2 AND (?3 IS NULL OR account_id = ?3)",
            params![from, to, account_id.as_deref()],
            |row| row.get(0),
        )?;
        let partial = collected_since.is_none_or(|value| value > from) || incomplete_turns > 0;
        let rate_snapshots = rows_to_json(&connection, "SELECT account_id, limit_id, limit_name, plan_type, primary_used_percent, primary_duration_mins, primary_resets_at, secondary_used_percent, secondary_duration_mins, secondary_resets_at, observed_at FROM rate_limit_snapshots WHERE observed_at >= ?1 AND observed_at < ?2 AND (?3 IS NULL OR account_id = ?3) ORDER BY observed_at DESC LIMIT 20", from, to, account_id.as_deref(), |row| Ok(json!({"accountId": row.get::<_, Option<String>>(0)?, "limitId": row.get::<_, Option<String>>(1)?, "limitName": row.get::<_, Option<String>>(2)?, "planType": row.get::<_, Option<String>>(3)?, "primary": {"usedPercent": row.get::<_, Option<i64>>(4)?, "windowDurationMins": row.get::<_, Option<i64>>(5)?, "resetsAt": row.get::<_, Option<i64>>(6)?}, "secondary": {"usedPercent": row.get::<_, Option<i64>>(7)?, "windowDurationMins": row.get::<_, Option<i64>>(8)?, "resetsAt": row.get::<_, Option<i64>>(9)?}, "observedAt": row.get::<_, i64>(10)?})))?;
        Ok(
            json!({"range": {"from": from, "to": to}, "coverage": {"collectedSince": collected_since, "partial": partial, "incompleteTurns": incomplete_turns, "historicalNativeSeparate": true}, "totals": totals, "daily": daily, "byModel": by_model, "byWorkspace": by_workspace, "outcomes": outcomes, "rateLimitSnapshots": rate_snapshots, "storageBytes": fs::metadata(&self.path).map(|metadata| metadata.len()).unwrap_or(0)}),
        )
    }
}

fn rows_to_json<F>(
    connection: &Connection,
    sql: &str,
    from: i64,
    to: i64,
    account_id: Option<&str>,
    map: F,
) -> Result<Vec<Value>>
where
    F: Fn(&rusqlite::Row<'_>) -> rusqlite::Result<Value>,
{
    let mut statement = connection.prepare(sql)?;
    let rows = statement.query_map(params![from, to, account_id], map)?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> TelemetryStore {
        TelemetryStore::open(PathBuf::from(":memory:")).expect("store")
    }

    #[test]
    fn duplicate_turn_usage_is_idempotent_and_categories_are_not_added_to_total() {
        let store = store();
        let event = json!({"method":"thread/tokenUsage/updated","params":{"threadId":"thread-a","turnId":"turn-a","tokenUsage":{"modelContextWindow":1000,"last":{"cacheWriteInputTokens":0,"cachedInputTokens":20,"inputTokens":100,"outputTokens":40,"reasoningOutputTokens":10,"totalTokens":140},"total":{"cacheWriteInputTokens":0,"cachedInputTokens":20,"inputTokens":100,"outputTokens":40,"reasoningOutputTokens":10,"totalTokens":140}}}});
        store.record_event(&event).unwrap();
        store.record_event(&event).unwrap();
        let overview = store.overview(0, now() + 1).unwrap();
        assert_eq!(overview["totals"]["totalTokens"], 140);
        assert_eq!(overview["totals"]["turns"], 1);
        assert_eq!(overview["totals"]["outputTokens"], 40);
    }

    #[test]
    fn repeated_usage_events_keep_one_coherent_highest_snapshot() {
        let store = store();
        let event = |total: i64, input: i64, cached: i64, output: i64, reasoning: i64| json!({"method":"thread/tokenUsage/updated","params":{"threadId":"thread-a","turnId":"turn-a","tokenUsage":{"last":{"cacheWriteInputTokens":3,"cachedInputTokens":cached,"inputTokens":input,"outputTokens":output,"reasoningOutputTokens":reasoning,"totalTokens":total},"total":{"cacheWriteInputTokens":3,"cachedInputTokens":cached,"inputTokens":input,"outputTokens":output,"reasoningOutputTokens":reasoning,"totalTokens":total}}}});
        store.record_event(&event(100, 80, 10, 20, 5)).unwrap();
        store.record_event(&event(110, 90, 12, 20, 6)).unwrap();
        let overview = store.overview(0, now() + 1).unwrap();
        assert_eq!(overview["totals"]["totalTokens"], 110);
        assert_eq!(overview["totals"]["inputTokens"], 90);
        assert_eq!(overview["totals"]["cachedInputTokens"], 12);
        assert_eq!(overview["totals"]["outputTokens"], 20);
        assert_eq!(overview["totals"]["reasoningOutputTokens"], 6);
        assert_eq!(overview["totals"]["incompleteTurns"], 0);
    }

    #[test]
    fn counter_regression_is_excluded_from_trusted_totals() {
        let store = store();
        let event = |total: i64| json!({"method":"thread/tokenUsage/updated","params":{"threadId":"thread-a","turnId":"turn-a","tokenUsage":{"last":{"cacheWriteInputTokens":0,"cachedInputTokens":0,"inputTokens":total,"outputTokens":0,"reasoningOutputTokens":0,"totalTokens":total},"total":{"cacheWriteInputTokens":0,"cachedInputTokens":0,"inputTokens":total,"outputTokens":0,"reasoningOutputTokens":0,"totalTokens":total}}}});
        store.record_event(&event(100)).unwrap();
        store.record_event(&event(40)).unwrap();
        let overview = store.overview(0, now() + 1).unwrap();
        assert_eq!(overview["totals"]["totalTokens"], 0);
        assert_eq!(overview["totals"]["turns"], 0);
        assert_eq!(overview["totals"]["incompleteTurns"], 1);
        assert_eq!(overview["coverage"]["partial"], true);
    }

    #[test]
    fn multi_bucket_limits_are_stored_as_distinct_snapshots() {
        let store = store();
        let response = RateLimitResponse {
            account_id: Some("account-a".into()),
            rate_limits: None,
            rate_limits_by_limit_id: Some(BTreeMap::from([
                (
                    String::from("codex"),
                    RateLimitSnapshot {
                        limit_id: Some("codex".into()),
                        ..Default::default()
                    },
                ),
                (
                    String::from("other"),
                    RateLimitSnapshot {
                        limit_id: Some("other".into()),
                        ..Default::default()
                    },
                ),
            ])),
            ..Default::default()
        };
        store.record_rate_limits(&response).unwrap();
        let overview = store.overview(0, now() + 1).unwrap();
        assert_eq!(overview["rateLimitSnapshots"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn account_scoped_observations_are_not_combined() {
        let store = store();
        let event = |thread: &str, turn: &str, tokens: i64| json!({"method":"thread/tokenUsage/updated","params":{"threadId":thread,"turnId":turn,"tokenUsage":{"last":{"cacheWriteInputTokens":0,"cachedInputTokens":0,"inputTokens":tokens,"outputTokens":0,"reasoningOutputTokens":0,"totalTokens":tokens},"total":{"cacheWriteInputTokens":0,"cachedInputTokens":0,"inputTokens":tokens,"outputTokens":0,"reasoningOutputTokens":0,"totalTokens":tokens}}}});
        store.set_account_id(Some("account-a")).unwrap();
        store
            .record_event(&event("thread-a", "turn-a", 10))
            .unwrap();
        store.set_account_id(Some("account-b")).unwrap();
        store
            .record_event(&event("thread-b", "turn-b", 20))
            .unwrap();
        let overview = store.overview(0, now() + 1).unwrap();
        assert_eq!(overview["totals"]["totalTokens"], 20);
        assert_eq!(overview["totals"]["turns"], 1);
    }
}
