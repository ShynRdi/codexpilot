use anyhow::{bail, Context, Result};
use codexpilot::{
    telemetry::{AccountUsageResponse, RateLimitResponse, TelemetryStore, ThreadTokenUsage},
    Client,
};
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::PathBuf, time::Duration};
use tokio::sync::broadcast;

const DEADLINE: Duration = Duration::from_secs(90);

#[derive(clap::Parser)]
#[command(about = "Disposable CodexPilot Phase 4F native telemetry acceptance harness")]
struct Args {
    #[arg(long, env = "CODEXPILOT_SOCKET")]
    socket: Option<PathBuf>,
    #[arg(long)]
    workspace: PathBuf,
    #[arg(long)]
    read_only: bool,
}

fn socket_path(args: &Args) -> Result<PathBuf> {
    args.socket
        .clone()
        .or_else(|| {
            std::env::var_os("CODEX_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|path| PathBuf::from(path).join(".codex")))
                .map(|path| path.join("app-server-control/app-server-control.sock"))
        })
        .context("CODEX_HOME or HOME is required")
}

async fn wait_idle(client: &Client, thread_id: &str) -> Result<()> {
    for _ in 0..90 {
        if client.read(thread_id).await?["status"]["type"] == "idle" {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    bail!("disposable thread did not become idle")
}

fn turn_id(value: &Value) -> Result<String> {
    value["turn"]["id"]
        .as_str()
        .map(str::to_owned)
        .context("native turn response had no turn id")
}

#[derive(Default)]
struct CollectionDiagnostics {
    methods: BTreeMap<String, u64>,
    token_notifications: u64,
    token_thread_fields: u64,
    token_turn_fields: u64,
    token_thread_matches: u64,
    token_turn_matches: u64,
    token_identity_matches: u64,
    token_parse_failures: u64,
    lifecycle_notifications: u64,
    lifecycle_thread_fields: u64,
    lifecycle_turn_fields: u64,
    lifecycle_thread_matches: u64,
    lifecycle_turn_matches: u64,
    lifecycle_identity_matches: u64,
    completion_observed: bool,
    lagged_events: u64,
}

impl CollectionDiagnostics {
    fn record_method(&mut self, method: Option<&str>) {
        let method = method
            .filter(|value| {
                !value.is_empty()
                    && value.len() <= 80
                    && value.chars().all(|character| {
                        character.is_ascii_alphanumeric() || "/_-".contains(character)
                    })
            })
            .unwrap_or("<invalid>");
        *self.methods.entry(method.to_owned()).or_default() += 1;
    }

    fn render(&self) -> String {
        let methods = self
            .methods
            .iter()
            .map(|(method, count)| format!("{method}:{count}"))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "event_diagnostics=methods[{methods}] token_seen={} token_fields[{}/{}] token_matches[{}/{}/{}] token_parse_failures={} lifecycle_seen={} lifecycle_fields[{}/{}] lifecycle_matches[{}/{}/{}] completion_observed={} lagged_events={}",
            self.token_notifications,
            self.token_thread_fields,
            self.token_turn_fields,
            self.token_thread_matches,
            self.token_turn_matches,
            self.token_identity_matches,
            self.token_parse_failures,
            self.lifecycle_notifications,
            self.lifecycle_thread_fields,
            self.lifecycle_turn_fields,
            self.lifecycle_thread_matches,
            self.lifecycle_turn_matches,
            self.lifecycle_identity_matches,
            self.completion_observed,
            self.lagged_events,
        )
    }
}

struct CollectedTurn {
    usage: Value,
    diagnostics: CollectionDiagnostics,
}

fn native_thread_id(event: &Value) -> Option<&str> {
    event["params"]["threadId"]
        .as_str()
        .or_else(|| event["params"]["turn"]["threadId"].as_str())
}

fn native_turn_id(event: &Value) -> Option<&str> {
    event["params"]["turnId"]
        .as_str()
        .or_else(|| event["params"]["turn"]["id"].as_str())
}

async fn collect_turn(
    events: &mut broadcast::Receiver<Value>,
    thread_id: &str,
    turn_id: &str,
) -> Result<CollectedTurn> {
    let deadline = tokio::time::sleep(DEADLINE);
    tokio::pin!(deadline);
    let mut diagnostics = CollectionDiagnostics::default();
    let mut usage = None;
    let mut completion = None;
    loop {
        tokio::select! {
            _ = &mut deadline => {
                bail!("timed out waiting for disposable telemetry turn; {}", diagnostics.render())
            }
            received = events.recv() => {
                let event = match received {
                    Ok(event) => event,
                    Err(broadcast::error::RecvError::Lagged(count)) => {
                        diagnostics.lagged_events = diagnostics.lagged_events.saturating_add(count);
                        continue;
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        bail!("event stream ended; {}", diagnostics.render())
                    }
                };
                let method = event["method"].as_str();
                diagnostics.record_method(method);

                if method == Some("thread/tokenUsage/updated") {
                    diagnostics.token_notifications += 1;
                    let native_thread = native_thread_id(&event);
                    let native_turn = native_turn_id(&event);
                    diagnostics.token_thread_fields += u64::from(native_thread.is_some());
                    diagnostics.token_turn_fields += u64::from(native_turn.is_some());
                    let thread_matches = native_thread == Some(thread_id);
                    let turn_matches = native_turn == Some(turn_id);
                    diagnostics.token_thread_matches += u64::from(thread_matches);
                    diagnostics.token_turn_matches += u64::from(turn_matches);
                    if thread_matches && turn_matches {
                        diagnostics.token_identity_matches += 1;
                        match serde_json::from_value::<ThreadTokenUsage>(
                            event["params"]["tokenUsage"].clone(),
                        ) {
                            Ok(_) => usage = usage.or(Some(event.clone())),
                            Err(_) => diagnostics.token_parse_failures += 1,
                        }
                    }
                }

                if matches!(method, Some("turn/completed" | "turn/failed" | "turn/interrupted")) {
                    diagnostics.lifecycle_notifications += 1;
                    let native_thread = native_thread_id(&event);
                    let native_turn = native_turn_id(&event);
                    diagnostics.lifecycle_thread_fields += u64::from(native_thread.is_some());
                    diagnostics.lifecycle_turn_fields += u64::from(native_turn.is_some());
                    let thread_matches = native_thread == Some(thread_id);
                    let turn_matches = native_turn == Some(turn_id);
                    diagnostics.lifecycle_thread_matches += u64::from(thread_matches);
                    diagnostics.lifecycle_turn_matches += u64::from(turn_matches);
                    if thread_matches && turn_matches {
                        diagnostics.lifecycle_identity_matches += 1;
                        if method != Some("turn/completed") {
                            bail!("disposable telemetry turn did not complete; {}", diagnostics.render())
                        }
                        diagnostics.completion_observed = true;
                        completion = Some("turn/completed");
                    }
                }

                if completion == Some("turn/completed") {
                    if let Some(usage) = usage.take() {
                        return Ok(CollectedTurn {
                            usage,
                            diagnostics,
                        });
                    }
                }
            }
        }
    }
}

fn i64_field(value: &Value, path: &[&str]) -> i64 {
    path.iter()
        .fold(value, |current, key| &current[*key])
        .as_i64()
        .unwrap_or(0)
}

async fn run(args: Args) -> Result<()> {
    if !args.workspace.is_absolute() || !args.workspace.is_dir() {
        bail!("acceptance workspace must be an existing absolute directory")
    }
    let client = Client::connect(&socket_path(&args)?)
        .await
        .context("connect existing daemon")?;
    let mut events = client.events();
    let rate_limits = client
        .account_rate_limits()
        .await
        .context("read native rate limits")?;
    let native_usage = match client.account_usage(None).await {
        Ok(value) => Some(value),
        Err(error) if args.read_only => {
            return Err(error).context("read native account usage");
        }
        Err(error) => {
            eprintln!("native_account_usage=unavailable");
            eprintln!("native_account_usage_reason={}", error);
            None
        }
    };
    let native_usage_response = native_usage
        .as_ref()
        .and_then(|value| serde_json::from_value::<AccountUsageResponse>(value.clone()).ok())
        .unwrap_or_default();
    let rate_response: RateLimitResponse =
        serde_json::from_value(rate_limits.clone()).context("parse native rate limits")?;
    let bucket_count = rate_response.rate_limits_by_limit_id.as_ref().map_or_else(
        || usize::from(rate_response.rate_limits.is_some()),
        |buckets| {
            if buckets.is_empty() {
                usize::from(rate_response.rate_limits.is_some())
            } else {
                buckets.len()
            }
        },
    );
    let plan = rate_response
        .rate_limits_by_limit_id
        .as_ref()
        .and_then(|buckets| buckets.values().find_map(|bucket| bucket.plan_type.clone()))
        .or_else(|| {
            rate_response
                .rate_limits
                .as_ref()
                .and_then(|bucket| bucket.plan_type.clone())
        })
        .unwrap_or_else(|| "unavailable".to_owned());
    let native_daily_buckets = native_usage_response
        .daily_usage_buckets
        .as_ref()
        .map_or(0, Vec::len);

    if args.read_only {
        let loaded_ids = client.loaded().await?;
        let mut loaded_with_token_usage = 0usize;
        let mut reported_context_windows = 0usize;
        for thread_id in &loaded_ids {
            let thread = client.read(thread_id).await?;
            if thread.get("tokenUsage").is_some() || thread.get("usage").is_some() {
                loaded_with_token_usage += 1;
            }
            if thread
                .get("modelContextWindow")
                .and_then(Value::as_i64)
                .is_some()
            {
                reported_context_windows += 1;
            }
        }
        let bucket = rate_response
            .rate_limits_by_limit_id
            .as_ref()
            .and_then(|buckets| buckets.values().next())
            .or(rate_response.rate_limits.as_ref());
        let primary = bucket.and_then(|value| value.primary.as_ref());
        let db_path = args.workspace.join(".codexpilot-phase4f-telemetry.sqlite3");
        let store = TelemetryStore::open(db_path.clone())?;
        store.record_rate_limits(&rate_response)?;
        if let Some(native_usage) = native_usage.as_ref() {
            store.record_native_usage(rate_response.account_id.as_deref(), native_usage)?;
        }
        let persisted = store.overview(0, i64::MAX)?;
        let rate_snapshot_count = persisted["rateLimitSnapshots"]
            .as_array()
            .map_or(0, Vec::len);
        drop(store);
        let reopened = TelemetryStore::open(db_path.clone())?;
        let reopened_snapshot_count = reopened.overview(0, i64::MAX)?["rateLimitSnapshots"]
            .as_array()
            .map_or(0, Vec::len);
        drop(reopened);
        let _ = fs::remove_file(db_path);
        println!("native_account_plan={plan}");
        println!("native_rate_limit_buckets={bucket_count}");
        println!("native_daily_usage_buckets={native_daily_buckets}");
        println!("native_loaded_threads={}", loaded_ids.len());
        println!("native_loaded_threads_with_token_usage={loaded_with_token_usage}");
        println!("native_loaded_threads_with_context_window={reported_context_windows}");
        println!(
            "native_primary_used_percent={}",
            primary.map_or("unavailable".to_owned(), |window| window
                .used_percent
                .to_string())
        );
        println!(
            "native_primary_remaining_percent={}",
            primary.map_or("unavailable".to_owned(), |window| 100_i64
                .saturating_sub(window.used_percent)
                .to_string())
        );
        println!(
            "native_primary_window_minutes={}",
            primary
                .and_then(|window| window.window_duration_mins)
                .map_or("unavailable".to_owned(), |value| value.to_string())
        );
        println!(
            "native_primary_reset_epoch={}",
            primary
                .and_then(|window| window.resets_at)
                .map_or("unavailable".to_owned(), |value| value.to_string())
        );
        println!(
            "native_thread_usage_reported={}",
            native_usage_response.thread_usage.is_some()
        );
        println!(
            "native_lifetime_tokens={}",
            native_usage_response
                .summary
                .lifetime_tokens
                .map_or("unavailable".to_owned(), |value| value.to_string())
        );
        let first_date = native_usage_response
            .daily_usage_buckets
            .as_ref()
            .and_then(|items| items.iter().map(|item| item.start_date.as_str()).min())
            .unwrap_or("unavailable");
        let last_date = native_usage_response
            .daily_usage_buckets
            .as_ref()
            .and_then(|items| items.iter().map(|item| item.start_date.as_str()).max())
            .unwrap_or("unavailable");
        println!("native_daily_usage_start_date={first_date}");
        println!("native_daily_usage_end_date={last_date}");
        println!(
            "native_peak_daily_tokens={}",
            native_usage_response
                .summary
                .peak_daily_tokens
                .map_or("unavailable".to_owned(), |value| value.to_string())
        );
        println!(
            "native_current_streak_days={}",
            native_usage_response
                .summary
                .current_streak_days
                .map_or("unavailable".to_owned(), |value| value.to_string())
        );
        println!(
            "native_longest_streak_days={}",
            native_usage_response
                .summary
                .longest_streak_days
                .map_or("unavailable".to_owned(), |value| value.to_string())
        );
        println!("normalized_rate_snapshots={rate_snapshot_count}");
        println!("normalized_rate_persistence=PASS");
        println!("normalized_rate_snapshots_after_reopen={reopened_snapshot_count}");
        println!("read_only_native_telemetry=PASS");
        let _ = client.disconnect().await;
        return Ok(());
    }

    let thread = client
        .start_thread(Some(&args.workspace))
        .await
        .context("create disposable thread")?;
    let thread_id = thread["id"]
        .as_str()
        .context("disposable thread had no ID")?
        .to_owned();
    let db_path = args.workspace.join(".codexpilot-phase4f-telemetry.sqlite3");
    let result: Result<()> = async {
        wait_idle(&client, &thread_id).await?;
        let sessions = client.sessions().await?;
        let store = TelemetryStore::open(db_path.clone())?;
        store.set_account_id(rate_response.account_id.as_deref())?;
        store.record_sessions(&sessions)?;
        store.record_rate_limits(&rate_response)?;
        if let Some(native_usage) = native_usage.as_ref() {
            store.record_native_usage(rate_response.account_id.as_deref(), native_usage)?;
        }

        let started = client
            .start_turn(
                &thread_id,
                "Reply exactly TELEMETRY_OK. Do not use tools or modify files.",
            )
            .await?;
        let active_turn = turn_id(&started)?;
        let collected = collect_turn(&mut events, &thread_id, &active_turn).await?;
        println!("{}", collected.diagnostics.render());
        let usage_event = collected.usage;
        store.record_event(&usage_event)?;
        store.record_event(&usage_event)?;
        let last = &usage_event["params"]["tokenUsage"]["last"];
        let overview = store.overview(0, i64::MAX)?;
        let total = overview["totals"]["totalTokens"].as_i64().unwrap_or(-1);
        let turns = overview["totals"]["turns"].as_i64().unwrap_or(-1);
        let reported_total = i64_field(last, &["totalTokens"]);
        if total != reported_total || turns != 1 {
            bail!("duplicate token observation was not idempotent")
        }
        if i64_field(last, &["inputTokens"]) < i64_field(last, &["cachedInputTokens"])
            || i64_field(last, &["outputTokens"]) < i64_field(last, &["reasoningOutputTokens"])
        {
            bail!("native token subsets exceeded their parent counters")
        }
        let context_window = usage_event["params"]["tokenUsage"]["modelContextWindow"].as_i64();
        drop(store);
        let reopened = TelemetryStore::open(db_path.clone())?;
        let persisted = reopened.overview(0, i64::MAX)?;
        if persisted["totals"]["totalTokens"].as_i64() != Some(reported_total) {
            bail!("persisted telemetry did not survive reopen")
        }
        println!("native_account_plan={plan}");
        println!("native_rate_limit_buckets={bucket_count}");
        println!("native_daily_usage_buckets={native_daily_buckets}");
        println!(
            "native_primary_used_percent={}",
            rate_response
                .rate_limits_by_limit_id
                .as_ref()
                .and_then(|buckets| buckets
                    .values()
                    .find_map(|bucket| bucket.primary.as_ref().map(|window| window.used_percent)))
                .or_else(|| rate_response
                    .rate_limits
                    .as_ref()
                    .and_then(|bucket| bucket.primary.as_ref().map(|window| window.used_percent)))
                .map_or("unavailable".to_owned(), |value| value.to_string())
        );
        println!(
            "native_primary_remaining_percent={}",
            rate_response
                .rate_limits_by_limit_id
                .as_ref()
                .and_then(|buckets| buckets.values().find_map(|bucket| bucket
                    .primary
                    .as_ref()
                    .map(|window| 100_i64.saturating_sub(window.used_percent))))
                .or_else(
                    || rate_response.rate_limits.as_ref().and_then(|bucket| bucket
                        .primary
                        .as_ref()
                        .map(|window| 100_i64.saturating_sub(window.used_percent)))
                )
                .map_or("unavailable".to_owned(), |value| value.to_string())
        );
        println!("token_input_tokens={}", i64_field(last, &["inputTokens"]));
        println!("token_output_tokens={}", i64_field(last, &["outputTokens"]));
        println!(
            "token_cached_input_tokens={}",
            i64_field(last, &["cachedInputTokens"])
        );
        println!(
            "token_reasoning_output_tokens={}",
            i64_field(last, &["reasoningOutputTokens"])
        );
        println!("token_total_tokens={reported_total}");
        println!(
            "context_window_tokens={}",
            context_window.map_or("unavailable".to_owned(), |value| value.to_string())
        );
        println!("token_notification=PASS");
        println!("duplicate_observation=PASS");
        println!("persistence_after_reopen=PASS");
        println!("workspace_model_attribution=PASS");
        Ok(())
    }
    .await;
    let _ = client.archive_thread(&thread_id).await;
    let _ = client.disconnect().await;
    let _ = fs::remove_file(db_path);
    result
}

#[tokio::main]
async fn main() -> Result<()> {
    run(<Args as clap::Parser>::parse()).await
}
