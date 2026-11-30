use anyhow::{anyhow, bail, Context, Result};
use clap::Parser;
use codexpilot::{is_server_request, relevant_event, Client};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{sync::broadcast, time::timeout};

const EVENT_DEADLINE: Duration = Duration::from_secs(120);

#[derive(Parser)]
#[command(about = "Disposable real-host Phase 0/1 acceptance harness")]
struct Args {
    #[arg(long, env = "CODEXPILOT_SOCKET")]
    socket: Option<PathBuf>,
    #[arg(long)]
    workspace: PathBuf,
}

fn thread_id(thread: &Value) -> Result<&str> {
    thread
        .get("id")
        .and_then(Value::as_str)
        .context("thread/start returned no thread id")
}

fn event_turn_id(event: &Value) -> Option<&str> {
    event["params"]["turn"]["id"]
        .as_str()
        .or_else(|| event["params"]["turnId"].as_str())
}

fn event_status(event: &Value) -> Option<&str> {
    event["params"]["turn"]["status"].as_str()
}

async fn wait_for_event(
    events: &mut broadcast::Receiver<Value>,
    thread: &str,
    method: &str,
    turn: Option<&str>,
) -> Result<Value> {
    timeout(EVENT_DEADLINE, async {
        loop {
            let event = events
                .recv()
                .await
                .map_err(|_| anyhow!("event stream ended or lagged"))?;
            if event["method"] == "pilot/disconnected" {
                bail!("daemon disconnected during {method}");
            }
            if is_server_request(&event) {
                // Server requests, including approvals, are deliberately never answered.
                continue;
            }
            if event["method"] == method
                && relevant_event(&event, thread)
                && turn.is_none_or(|expected| event_turn_id(&event) == Some(expected))
            {
                return Ok(event);
            }
        }
    })
    .await
    .context("timed out waiting for lifecycle event")?
}

fn safe_workspace(path: &Path) -> Result<()> {
    if !path.is_absolute() || !path.is_dir() {
        bail!("acceptance workspace must be an existing absolute directory");
    }
    Ok(())
}

fn legacy_candidate(snapshot: &Value, current: &str) -> Option<String> {
    snapshot["workspaces"]
        .as_object()?
        .values()
        .flat_map(Value::as_array)
        .flatten()
        .find_map(|entry| {
            let loaded = entry["loadedOnDaemon"].as_bool().unwrap_or(true);
            let id = entry["thread"]["id"].as_str()?;
            let status = entry["thread"]["status"]["type"].as_str();
            (!loaded && id != current && status != Some("active")).then(|| id.to_owned())
        })
}

async fn run(args: Args) -> Result<()> {
    safe_workspace(&args.workspace)?;
    let socket = args.socket.unwrap_or_else(|| {
        std::env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|path| PathBuf::from(path).join(".codex")))
            .expect("HOME or CODEX_HOME required")
            .join("app-server-control/app-server-control.sock")
    });

    let primary = Client::connect(&socket)
        .await
        .map_err(|_| anyhow!("connect primary client failed"))?;
    let observer = Client::connect(&socket)
        .await
        .map_err(|_| anyhow!("connect observer client failed"))?;
    let mut primary_events = primary.events();
    let mut observer_events = observer.events();

    let created = primary
        .start_thread(Some(&args.workspace))
        .await
        .map_err(|_| anyhow!("explicit disposable thread creation failed"))?;
    let id = thread_id(&created)?.to_owned();
    let result: Result<()> = async {
    let loaded = observer
        .loaded()
        .await
        .map_err(|_| anyhow!("created thread discovery failed"))?;
    if !loaded.contains(&id) {
        bail!("created thread was not discovered as loaded");
    }

    let bootstrap = primary
        .start_turn(
            &id,
            "Reply exactly PILOT_BOOTSTRAP_OK. Do not use tools and do not change files.",
        )
        .await
        .map_err(|_| anyhow!("disposable thread bootstrap task failed"))?;
    let bootstrap_turn = bootstrap["turn"]["id"]
        .as_str()
        .context("bootstrap task returned no turn id")?
        .to_owned();
    wait_for_event(
        &mut primary_events,
        &id,
        "turn/started",
        Some(&bootstrap_turn),
    )
    .await?;
    wait_for_event(
        &mut primary_events,
        &id,
        "turn/completed",
        Some(&bootstrap_turn),
    )
    .await?;

    let attached = match observer.attach_loaded(&id).await {
        Ok(thread) => thread,
        Err(error) => {
            let message = error.to_string();
            let class = if message.contains("not loaded") {
                "not-loaded-preflight"
            } else if message.contains("identity mismatch") {
                "identity-mismatch"
            } else if message.contains("RPC rejected") {
                "server-rpc-error"
            } else {
                "transport-or-response-error"
            };
            bail!("exact loaded-thread attachment failed ({class})");
        }
    };
    if thread_id(&attached)? != id {
        bail!("attachment returned a different thread identity");
    }

    let remote = observer
        .start_turn(
            &id,
            "Reply exactly PILOT_REMOTE_OK. Do not use tools and do not change files.",
        )
        .await
        .map_err(|_| anyhow!("harmless observer task submission failed"))?;
    let remote_turn = remote["turn"]["id"]
        .as_str()
        .context("remote task returned no turn id")?
        .to_owned();
    wait_for_event(&mut primary_events, &id, "turn/started", Some(&remote_turn)).await?;
    wait_for_event(
        &mut primary_events,
        &id,
        "turn/completed",
        Some(&remote_turn),
    )
    .await?;
    wait_for_event(
        &mut observer_events,
        &id,
        "turn/completed",
        Some(&remote_turn),
    )
    .await?;
    let remote_history = observer
        .history(&id)
        .await
        .map_err(|_| anyhow!("remote task history read failed"))?;
    if !remote_history
        .iter()
        .any(|turn| turn.to_string().contains("PILOT_REMOTE_OK"))
    {
        bail!("completed remote output was not present in read-only history");
    }

    let sync = primary
        .start_turn(
            &id,
            "Reply exactly PILOT_SYNC_OK. Do not use tools and do not change files.",
        )
        .await
        .map_err(|_| anyhow!("harmless primary task submission failed"))?;
    let sync_turn = sync["turn"]["id"]
        .as_str()
        .context("primary task returned no turn id")?
        .to_owned();
    wait_for_event(&mut observer_events, &id, "turn/started", Some(&sync_turn)).await?;
    wait_for_event(
        &mut observer_events,
        &id,
        "turn/completed",
        Some(&sync_turn),
    )
    .await?;
    wait_for_event(&mut primary_events, &id, "turn/completed", Some(&sync_turn)).await?;

    let steer = observer
        .start_turn(
            &id,
            "Generate a long harmless numbered list. Do not use tools or change files; wait for steering.",
        )
        .await
        .map_err(|_| anyhow!("steer test task submission failed"))?;
    let steer_turn = steer["turn"]["id"]
        .as_str()
        .context("steer test returned no turn id")?
        .to_owned();
    wait_for_event(&mut primary_events, &id, "turn/started", Some(&steer_turn)).await?;
    observer
        .steer(
            &id,
            &steer_turn,
            "Stop and reply exactly PILOT_STEER_OK without tools.",
        )
        .await
        .map_err(|_| anyhow!("exact active-turn steering failed"))?;
    wait_for_event(
        &mut primary_events,
        &id,
        "turn/completed",
        Some(&steer_turn),
    )
    .await?;
    wait_for_event(
        &mut observer_events,
        &id,
        "turn/completed",
        Some(&steer_turn),
    )
    .await?;

    let interrupt = primary
        .start_turn(
            &id,
            "Generate a long harmless numbered list. Do not use tools or change files; do not finish quickly.",
        )
        .await
        .map_err(|_| anyhow!("interrupt test task submission failed"))?;
    let interrupt_turn = interrupt["turn"]["id"]
        .as_str()
        .context("interrupt test returned no turn id")?
        .to_owned();
    wait_for_event(
        &mut observer_events,
        &id,
        "turn/started",
        Some(&interrupt_turn),
    )
    .await?;
    primary
        .interrupt(&id, &interrupt_turn)
        .await
        .map_err(|_| anyhow!("exact active-turn interruption failed"))?;
    let completed_interrupt = wait_for_event(
        &mut observer_events,
        &id,
        "turn/completed",
        Some(&interrupt_turn),
    )
    .await?;
    if event_status(&completed_interrupt) != Some("interrupted") {
        bail!("interrupt response did not produce an interrupted completion");
    }
    wait_for_event(
        &mut primary_events,
        &id,
        "turn/completed",
        Some(&interrupt_turn),
    )
    .await?;

    if observer
        .steer(&id, &interrupt_turn, "stale action must be refused")
        .await
        .is_ok()
    {
        bail!("stale turn action was accepted");
    }

    observer
        .disconnect()
        .await
        .map_err(|_| anyhow!("observer graceful disconnect failed"))?;
    primary
        .read(&id)
        .await
        .map_err(|_| anyhow!("primary session unavailable after observer disconnect"))?;

    let snapshot = primary
        .sessions()
        .await
        .map_err(|_| anyhow!("session discovery for legacy-history check failed"))?;
    if let Some(legacy) = legacy_candidate(&snapshot, &id) {
        primary.history(&legacy).await.map_err(|_| {
            anyhow!("thread/turns/list did not support a safe unloaded stored session")
        })?;
        println!("LEGACY_HISTORY=PASS");
    } else {
        println!("LEGACY_HISTORY=NOT_TESTED_NO_SAFE_UNLOADED_ROW");
    }

    primary
        .archive_thread(&id)
        .await
        .map_err(|_| anyhow!("disposable thread cleanup failed"))?;

    primary
        .disconnect()
        .await
        .map_err(|_| anyhow!("primary graceful disconnect failed"))?;
    println!("THREAD_CREATION_DISCOVERY=PASS");
    println!("EXACT_ATTACHMENT=PASS");
    println!("TASK_COMPLETION_OUTPUT=PASS");
    println!("BIDIRECTIONAL_EVENTS=PASS");
    println!("EXACT_STEER=PASS");
    println!("EXACT_INTERRUPT=PASS");
    println!("STALE_TURN_REJECTION=PASS");
    println!("DISCONNECT_SESSION_AVAILABILITY=PASS");
    println!("APPROVAL_HANDLING=FAIL_CLOSED_NO_AUTO_RESPONSE");
    Ok(())
    }
    .await;
    if result.is_err() {
        let _ = observer.disconnect().await;
        let _ = primary.archive_thread(&id).await;
        let _ = primary.disconnect().await;
    }
    result
}

#[tokio::main]
async fn main() {
    match run(Args::parse()).await {
        Ok(()) => println!("PHASE01_REAL_ACCEPTANCE=PASS"),
        Err(error) => {
            eprintln!("PHASE01_REAL_ACCEPTANCE=FAIL: {error}");
            std::process::exit(1);
        }
    }
}
