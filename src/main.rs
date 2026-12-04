use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use codexpilot::{is_server_request, relevant_event, Client};
use serde_json::Value;
use std::{
    fs,
    net::SocketAddr,
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::io::{AsyncBufReadExt, BufReader};

mod server;

#[derive(Parser)]
#[command(version, about)]
struct Args {
    #[arg(long, env = "CODEXPILOT_SOCKET")]
    socket: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    /// Read-only handshake and loaded IDs.
    Probe,
    /// List stored and live sessions, grouped by exact cwd.
    Sessions,
    /// Read one session without loading it.
    Status { thread: Option<String> },
    /// Read paginated history, newest turn first.
    History { thread: String },
    /// Attach only to a thread already loaded on this daemon.
    Attach { thread: String },
    /// Explicitly start a new thread on this daemon.
    New {
        /// Optional working directory for the new thread.
        #[arg(long)]
        cwd: Option<PathBuf>,
    },
    /// Explicitly archive one exact thread, intended for disposable cleanup.
    Archive { thread: String },
    /// Start the CodexPilot user service. Never starts the native Codex daemon.
    Start,
    /// Stop the CodexPilot user service. Native Codex is not touched.
    Stop,
    /// Restart only the CodexPilot user service.
    Restart,
    /// Inspect local installation readiness without exposing secrets.
    Doctor,
    /// Print the local operator's current one-time pairing code, if available.
    Pair,
    /// Update is intentionally explicit and artifact-driven; no remote script is executed.
    Update,
    /// Stop CodexPilot and preserve user data. Purging requires a separately reviewed procedure.
    Uninstall,
    /// Serve the authenticated mobile web application and proxy the existing daemon.
    Serve {
        /// TCP address. Loopback is the safe default; choose a private interface explicitly for LAN/VPN use.
        #[arg(long, env = "CODEXPILOT_BIND", default_value = "127.0.0.1:8787")]
        bind: SocketAddr,
        /// Compiled Vite output directory.
        #[arg(long, env = "CODEXPILOT_WEB_DIR", default_value = "web/dist")]
        web_dir: PathBuf,
        /// Persistent device pairing configuration path.
        #[arg(long, env = "CODEXPILOT_CONFIG")]
        config: Option<PathBuf>,
        /// Optional PEM certificate for direct HTTPS.
        #[arg(long, env = "CODEXPILOT_TLS_CERT")]
        tls_cert: Option<PathBuf>,
        /// Optional PEM private key for direct HTTPS.
        #[arg(long, env = "CODEXPILOT_TLS_KEY")]
        tls_key: Option<PathBuf>,
        /// Mark auth cookies Secure when TLS terminates at a trusted reverse proxy.
        #[arg(long, env = "CODEXPILOT_SECURE_COOKIES", default_value_t = false)]
        secure_cookies: bool,
    },
}
fn output(v: &Value) {
    println!("{}", v);
}
#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    if is_management(&args.command) {
        return management_command(&args.command).await;
    }
    let path = match args.socket {
        Some(path) => path,
        None => {
            let home = std::env::var_os("CODEX_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".codex")))
                .context("HOME or CODEX_HOME required")?;
            home.join("app-server-control/app-server-control.sock")
        }
    };
    let client = Client::connect(&path)
        .await
        .context("connect existing Codex daemon; no daemon was started or restarted")?;
    match args.command {
        Command::Probe => println!(
            "{}",
            serde_json::json!({"handshake":"ok","loadedIds":client.loaded().await?})
        ),
        Command::Sessions => output(&client.sessions().await?),
        Command::Status {
            thread: Some(thread),
        } => output(&client.read(&thread).await?),
        Command::History { thread } => output(&Value::Array(client.history(&thread).await?)),
        Command::New { cwd } => output(&client.start_thread(cwd.as_deref()).await?),
        Command::Archive { thread } => {
            client.archive_thread(&thread).await?;
            println!("archived");
        }
        Command::Serve {
            bind,
            web_dir,
            config,
            tls_cert,
            tls_key,
            secure_cookies,
        } => {
            server::run(
                client,
                server::ServerOptions {
                    bind,
                    web_dir,
                    config,
                    tls_cert,
                    tls_key,
                    secure_cookies,
                },
            )
            .await?;
        }
        Command::Attach { thread } => {
            let mut events = client.events();
            output(&client.attach_loaded(&thread).await?);
            eprintln!("Attached to existing thread. Commands: status | send TEXT | steer TURN_ID TEXT | interrupt TURN_ID | quit. No approval is automatically granted. Keep the original TUI open.");
            let mut lines = BufReader::new(tokio::io::stdin()).lines();
            loop {
                tokio::select! {
                    line = lines.next_line() => {
                        let Some(line) = line? else { break; };
                        let line = line.trim();
                        if line == "quit" { break; }
                        let result = if line == "status" { client.read(&thread).await }
                        else if let Some(text) = line.strip_prefix("send ") { client.start_turn(&thread,text).await }
                        else if let Some(rest) = line.strip_prefix("steer ") {
                            if let Some((turn,text)) = rest.split_once(' ') { client.steer(&thread,turn,text).await }
                            else { eprintln!("usage: steer TURN_ID TEXT"); continue; }
                        } else if let Some(turn) = line.strip_prefix("interrupt ") { client.interrupt(&thread,turn).await }
                        else { eprintln!("Unknown command"); continue; };
                        match result { Ok(v) => output(&v), Err(e) => eprintln!("{e:#}") }
                    }
                    event = events.recv() => match event {
                        Ok(v) if v["method"] == "pilot/disconnected" => bail!("daemon connection lost; inspect original TUI before retrying"),
                        Ok(v) if relevant_event(&v,&thread) => output(&v),
                        Ok(v) if is_server_request(&v) => eprintln!("Server request received; not automatically answered: {}",v["method"]),
                        Ok(_) => {},
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => { eprintln!("Missed {n} events; re-read status/history; stream is incomplete"); },
                        Err(_) => bail!("event channel closed"),
                    }
                }
            }
            client.disconnect().await?;
        }
        _ => unreachable!("management commands are handled before daemon connection"),
    }
    Ok(())
}

fn is_management(command: &Command) -> bool {
    matches!(
        command,
        Command::Start
            | Command::Stop
            | Command::Restart
            | Command::Doctor
            | Command::Pair
            | Command::Update
            | Command::Uninstall
            | Command::Status { thread: None }
    )
}

async fn management_command(command: &Command) -> Result<()> {
    match command {
        Command::Start | Command::Stop | Command::Restart => {
            let action = match command { Command::Start => "start", Command::Stop => "stop", _ => "restart" };
            run_fixed("systemctl", &["--user", action, "codexpilot.service"]).await
        }
        Command::Status { thread: None } => {
            run_fixed("systemctl", &["--user", "--no-pager", "--plain", "status", "codexpilot.service"]).await
        }
        Command::Doctor => doctor().await,
        Command::Pair => print_pairing_code(),
        Command::Update => bail!("automatic update is disabled; download a verified release artifact and run scripts/install.sh --artifact PATH --checksums PATH"),
        Command::Uninstall => {
            run_fixed("systemctl", &["--user", "disable", "--now", "codexpilot.service"]).await?;
            println!("CodexPilot service stopped and disabled; configuration, credentials, databases and native Codex data were preserved.");
            Ok(())
        }
        _ => unreachable!("management command dispatch"),
    }
}

async fn run_fixed(program: &str, args: &[&str]) -> Result<()> {
    let status = tokio::process::Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .status()
        .await
        .with_context(|| format!("run {program}"))?;
    if !status.success() {
        bail!("{program} exited with {status}");
    }
    Ok(())
}

async fn doctor() -> Result<()> {
    let socket = std::env::var_os("CODEXPILOT_SOCKET")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("CODEX_HOME")
                .map(PathBuf::from)
                .map(|p| p.join("app-server-control/app-server-control.sock"))
        })
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|p| PathBuf::from(p).join(".codex/app-server-control/app-server-control.sock"))
        });
    let web_dir = std::env::var_os("CODEXPILOT_WEB_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("web/dist"));
    let config = std::env::var_os("CODEXPILOT_CONFIG")
        .map(PathBuf::from)
        .or_else(default_config_path);
    println!(
        "platform: {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    println!("codexpilot: {}", env!("CARGO_PKG_VERSION"));
    println!(
        "codex: {}",
        command_version("codex")
            .await
            .unwrap_or_else(|| "unavailable".to_owned())
    );
    println!(
        "service status: {}",
        command_status("systemctl", &["--user", "is-active", "codexpilot.service"])
            .await
            .unwrap_or_else(|| "unavailable".to_owned())
    );
    println!(
        "bind: {}",
        std::env::var("CODEXPILOT_BIND").unwrap_or_else(|_| "127.0.0.1:8787 (default)".to_owned())
    );
    println!(
        "native socket: {}",
        socket.as_deref().is_some_and(Path::exists)
    );
    println!("service assets: {}", web_dir.join("index.html").is_file());
    println!("config: {}", config.as_deref().is_some_and(Path::exists));
    println!(
        "config permissions: {}",
        config.as_deref().map(safe_permissions).unwrap_or(false)
    );
    println!(
        "push subject configured: {}",
        std::env::var_os("CODEXPILOT_VAPID_SUBJECT").is_some()
    );
    println!(
        "https readiness: {}",
        std::env::var_os("CODEXPILOT_TLS_CERT").is_some()
            && std::env::var_os("CODEXPILOT_TLS_KEY").is_some()
    );
    Ok(())
}

async fn command_version(program: &str) -> Option<String> {
    let output = tokio::process::Command::new(program)
        .arg("--version")
        .output()
        .await
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!value.is_empty() && value.len() < 120 && !value.contains('/')).then_some(value)
}

async fn command_status(program: &str, args: &[&str]) -> Option<String> {
    let output = tokio::process::Command::new(program)
        .args(args)
        .output()
        .await
        .ok()?;
    let value = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!value.is_empty()
        && value.len() < 40
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        }))
    .then_some(value)
}

fn default_config_path() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
        .map(|p| p.join("codexpilot/config.json"))
}

fn safe_permissions(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .map(|m| m.permissions().mode() & 0o077 == 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        true
    }
}

fn print_pairing_code() -> Result<()> {
    let path = std::env::var_os("CODEXPILOT_CONFIG")
        .map(PathBuf::from)
        .or_else(default_config_path)
        .context("configuration path unavailable")?;
    let value: Value = serde_json::from_slice(
        &fs::read(&path)
            .with_context(|| format!("read local configuration at {}", path.display()))?,
    )
    .context("invalid CodexPilot configuration")?;
    let pairing = value
        .get("pairing")
        .or_else(|| value.get("pairingCode"))
        .context("no active pairing challenge; start CodexPilot to create one")?;
    let code = pairing
        .get("code")
        .or_else(|| pairing.get("pairingCode"))
        .and_then(Value::as_str)
        .context("pairing challenge has no code")?;
    println!("Pairing code (local operator only): {code}");
    if let Some(expires) = pairing.get("expiresAt").and_then(Value::as_i64) {
        println!("Expires at (unix): {expires}");
    }
    Ok(())
}
