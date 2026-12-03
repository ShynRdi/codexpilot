use anyhow::{anyhow, bail, Context, Result};
use clap::Parser;
use codexpilot::{relevant_event, ApprovalDecision, Client};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    sync::broadcast,
    time::{sleep, timeout},
};

const EVENT_DEADLINE: Duration = Duration::from_secs(90);

#[derive(Parser)]
#[command(about = "Disposable CodexPilot Phase 4B native acceptance harness")]
struct Args {
    #[arg(long, env = "CODEXPILOT_SOCKET")]
    socket: Option<PathBuf>,
    #[arg(long)]
    workspace: PathBuf,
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

fn turn_id(value: &Value) -> Result<String> {
    value["turn"]["id"]
        .as_str()
        .map(str::to_owned)
        .context("native turn response had no turn id")
}

fn event_turn_id(value: &Value) -> Option<&str> {
    value["params"]["turn"]["id"]
        .as_str()
        .or_else(|| value["params"]["turnId"].as_str())
}

async fn wait_for_turn(
    events: &mut broadcast::Receiver<Value>,
    thread: &str,
    turn: &str,
) -> Result<&'static str> {
    timeout(EVENT_DEADLINE, async {
        loop {
            let event = events
                .recv()
                .await
                .map_err(|_| anyhow!("event stream ended or lagged"))?;
            if event["method"] == "pilot/disconnected" {
                bail!("daemon disconnected during disposable acceptance");
            }
            if relevant_event(&event, thread) && event_turn_id(&event) == Some(turn) {
                match event["method"].as_str() {
                    Some("turn/completed") => return Ok("completed"),
                    Some("turn/failed") => return Ok("failed"),
                    Some("turn/interrupted") => return Ok("interrupted"),
                    _ => {}
                }
            }
        }
    })
    .await
    .context("timed out waiting for disposable turn")?
}

async fn wait_for_approval(
    events: &mut broadcast::Receiver<Value>,
    thread: &str,
    turn: &str,
) -> Result<Option<Value>> {
    timeout(Duration::from_secs(45), async {
        loop {
            let event = events
                .recv()
                .await
                .map_err(|_| anyhow!("event stream ended or lagged"))?;
            if event["method"] == "pilot/approval/request"
                && event["params"]["threadId"] == thread
                && event_turn_id(&event) == Some(turn)
            {
                return Ok(Some(event));
            }
            if event["method"] == "turn/completed" || event["method"] == "turn/failed" {
                return Ok(None);
            }
        }
    })
    .await
    .unwrap_or(Ok(None))
}

async fn wait_idle(client: &Client, thread: &str) -> Result<()> {
    for _ in 0..45 {
        let value = client.read(thread).await?;
        if value["status"]["type"] == "idle" {
            return Ok(());
        }
        sleep(Duration::from_secs(1)).await;
    }
    bail!("disposable thread did not become idle")
}

fn disposable_png(path: &Path) -> Result<()> {
    fs::write(path, [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'])?;
    Ok(())
}

async fn run(args: Args) -> Result<()> {
    if !args.workspace.is_absolute() || !args.workspace.is_dir() {
        bail!("acceptance workspace must be an existing absolute directory");
    }
    let socket = socket_path(&args)?;
    let client = Client::connect(&socket)
        .await
        .context("connect disposable client")?;
    let mut events = client.events();
    let thread = client
        .start_thread(Some(&args.workspace))
        .await
        .context("create disposable native thread")?;
    let id = thread["id"]
        .as_str()
        .context("thread id missing")?
        .to_owned();
    let result: Result<()> = async {
        if !client.loaded().await?.contains(&id) {
            bail!("created thread was not discovered as loaded");
        }
        wait_idle(&client, &id).await?;
        let models = client.model_list().await?;
        if !models["data"].is_array() {
            bail!("model discovery returned invalid data");
        }
        client
            .set_thread_name(&id, "CodexPilot Phase 4B disposable")
            .await?;
        client
            .goal_set(&id, json!({"objective":"disposable acceptance goal","status":"active"}))
            .await
            .context("set disposable goal")?;
        client.goal_get(&id).await.context("read disposable goal")?;
        client.goal_clear(&id).await.context("clear disposable goal")?;
        wait_idle(&client, &id).await?;

        let bootstrap = client
            .start_turn(&id, "Reply exactly PILOT_PHASE4B_BOOTSTRAP. Do not use tools.")
            .await
            .context("start bootstrap turn")?;
        let bootstrap_turn = turn_id(&bootstrap)?;
        if wait_for_turn(&mut events, &id, &bootstrap_turn).await? != "completed" {
            bail!("disposable bootstrap did not complete");
        }
        let compact = client.compact_thread(&id).await?;
        if let Some(compact_turn) = compact["turn"]["id"].as_str() {
            let _ = wait_for_turn(&mut events, &id, compact_turn).await?;
        }
        wait_idle(&client, &id).await?;

        client.unsubscribe_thread(&id).await?;
        let unloaded = !client.loaded().await?.contains(&id);
        let resumed = client.resume_thread(&id).await?;
        if resumed["id"].as_str() != Some(id.as_str()) {
            bail!("resume returned a different thread");
        }
        wait_idle(&client, &id).await?;
        println!(
            "phase4b_resume={}",
            if unloaded { "UNLOADED_PASS" } else { "LOADED_ATTACHMENT_PASS" }
        );

        let image = args.workspace.join("phase4b-image.png");
        disposable_png(&image)?;
        let image_turn = client
            .start_turn_with_inputs(
                &id,
                "Reply exactly PILOT_PHASE4B_IMAGE. Do not use tools.",
                vec![json!({"type":"localImage","path":image,"detail":"auto"})],
            )
            .await?;
        let image_turn_id = turn_id(&image_turn)?;
        let image_result = wait_for_turn(&mut events, &id, &image_turn_id).await?;
        if image_result == "failed" {
            bail!("native image input was rejected by the disposable session");
        }
        let _ = fs::remove_file(image);

        let approval_turn = client
            .start_turn(
                &id,
                "Use your command execution tool to run exactly: printf PILOT_PHASE4B_APPROVAL. Wait for the native approval decision before continuing.",
            )
            .await?;
        let approval_turn_id = turn_id(&approval_turn)?;
        if let Some(request) = wait_for_approval(&mut events, &id, &approval_turn_id).await? {
            let request_id = request["params"]["requestId"].clone();
            let choices = request["params"]["availableDecisions"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            if choices.iter().any(|choice| choice == "decline") {
                client
                    .respond_approval(
                        request_id,
                        &id,
                        &approval_turn_id,
                        ApprovalDecision::Decline,
                    )
                    .await?;
                let _ = wait_for_turn(&mut events, &id, &approval_turn_id).await?;
                println!("phase4b_approval=PASS");
            } else if choices.iter().any(|choice| choice == "cancel") {
                client
                    .respond_approval(
                        request_id,
                        &id,
                        &approval_turn_id,
                        ApprovalDecision::Cancel,
                    )
                    .await?;
                let _ = wait_for_turn(&mut events, &id, &approval_turn_id).await?;
                println!("phase4b_approval=CANCEL_PASS");
            } else {
                let _ = client.interrupt(&id, &approval_turn_id).await;
                println!("phase4b_approval=OBSERVED_NO_SAFE_DECLINE");
            }
        } else {
            let _ = client.interrupt(&id, &approval_turn_id).await;
            println!("phase4b_approval=NOT_OBSERVED");
        }
        let history = client.history(&id).await?;
        if history.is_empty() {
            bail!("disposable history was empty");
        }
        println!("phase4b_native=PASS");
        Ok(())
    }
    .await;
    let _ = client.archive_thread(&id).await;
    let _ = client.disconnect().await;
    result
}

#[tokio::main]
async fn main() -> Result<()> {
    run(Args::parse()).await
}
