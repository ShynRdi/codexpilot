use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use codexpilot::{
    connection_setup::{self, ConnectionConfig},
    is_server_request, platform, relevant_event, Client,
};
use qrcode::{render::svg, render::unicode, EcLevel, QrCode};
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
    Pair {
        #[arg(long)]
        new: bool,
        #[arg(long)]
        qr: bool,
        #[arg(long, value_name = "PATH")]
        svg: Option<PathBuf>,
    },
    /// Create or replace the local, secret-free connection provider setup.
    Setup {
        #[arg(long)]
        provider: Option<String>,
        #[arg(long, env = "CODEXPILOT_BIND", default_value = "127.0.0.1:8787")]
        bind: SocketAddr,
        #[arg(long)]
        endpoint: Option<String>,
        #[arg(long)]
        tunnel_name: Option<String>,
    },
    /// Inspect or explicitly mutate the configured connection provider.
    Connect {
        #[command(subcommand)]
        command: ConnectCommand,
    },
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

#[derive(Subcommand)]
enum ConnectCommand {
    Status,
    Doctor,
    Start {
        #[arg(long)]
        experimental: bool,
    },
    Stop,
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
        None => platform::default_native_endpoint()?,
    };
    if matches!(&args.command, Command::Serve { .. }) {
        if let Command::Serve {
            bind,
            web_dir,
            config,
            tls_cert,
            tls_key,
            secure_cookies,
        } = args.command
        {
            // Codex is an optional runtime provider for the HTTP service. A
            // disconnected or absent native endpoint must not prevent setup,
            // pairing, diagnostics or managed ACP sessions from starting.
            let client = Client::connect(&path).await.ok();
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
            return Ok(());
        }
    }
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
                Some(client),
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
            | Command::Pair { .. }
            | Command::Setup { .. }
            | Command::Connect { .. }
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
        Command::Pair { new, qr, svg } => print_pairing_code(*new, *qr, svg.as_deref()).await,
        Command::Setup {
            provider,
            bind,
            endpoint,
            tunnel_name,
        } => setup_connection(provider.as_deref(), *bind, endpoint.clone(), tunnel_name.clone()),
        Command::Connect { command } => manage_connection(command).await,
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
    if let Ok(snapshot) = platform::snapshot() {
        println!("service manager: {}", snapshot.service_manager);
        println!("native transport: {}", snapshot.native_transport);
        println!("config directory: {}", snapshot.paths.config_dir.display());
        println!("data directory: {}", snapshot.paths.data_dir.display());
    }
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
    platform::default_config_path().ok()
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

fn connection_config_path() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("CODEXPILOT_CONNECTION_CONFIG") {
        return Ok(PathBuf::from(path));
    }
    Ok(platform::application_paths()?
        .config_dir
        .join("connections.json"))
}

fn setup_connection(
    provider: Option<&str>,
    bind: SocketAddr,
    endpoint: Option<String>,
    tunnel_name: Option<String>,
) -> Result<()> {
    let provider = match provider {
        Some(provider) => provider.to_owned(),
        None => interactive_provider()?,
    };
    let config = ConnectionConfig {
        provider,
        bind: bind.to_string(),
        endpoint,
        tunnel_name,
        pid: None,
    };
    let path = connection_config_path()?;
    println!(
        "Planned local changes: write {} and keep the backend on {}",
        path.display(),
        config.bind
    );
    if std::env::var_os("CODEXPILOT_NONINTERACTIVE").is_none() && std::env::var_os("CI").is_none() {
        print!("Apply this connection configuration? [y/N] ");
        use std::io::Write;
        std::io::stdout().flush()?;
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
            bail!("setup cancelled; no connection changes were applied")
        }
    }
    connection_setup::save(&path, &config)?;
    println!(
        "{}",
        serde_json::json!({"configured": true, "path": path, "connection": config})
    );
    Ok(())
}

fn interactive_provider() -> Result<String> {
    println!(
        "Detected platform: {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    println!("Choose a private connection provider:");
    for (index, provider) in connection_setup::PROVIDERS.iter().enumerate() {
        println!("  {}. {}", index + 1, provider);
    }
    print!("Provider [1]: ");
    use std::io::Write;
    std::io::stdout().flush()?;
    let mut choice = String::new();
    std::io::stdin().read_line(&mut choice)?;
    let index = choice
        .trim()
        .parse::<usize>()
        .unwrap_or(1)
        .saturating_sub(1);
    connection_setup::PROVIDERS
        .get(index)
        .map(|provider| (*provider).to_owned())
        .context("invalid connection provider selection")
}

async fn manage_connection(command: &ConnectCommand) -> Result<()> {
    let path = connection_config_path()?;
    let config = connection_setup::load(&path)?;
    match command {
        ConnectCommand::Status => {
            let Some(config) = config else {
                println!("{}", serde_json::json!({"configured": false, "path": path}));
                return Ok(());
            };
            let available = match config.start_plan()? {
                Some(plan) => command_version(plan.program).await.is_some(),
                None => true,
            };
            println!(
                "{}",
                serde_json::json!({"configured": true, "path": path, "connection": config, "providerCommandAvailable": available})
            );
            Ok(())
        }
        ConnectCommand::Doctor => {
            let Some(config) = config else {
                println!("no connection setup found; run codexpilot setup --provider loopback");
                return Ok(());
            };
            config.validate()?;
            println!("provider: {}", config.provider);
            if let Some(plan) = config.start_plan()? {
                let version = command_version(plan.program)
                    .await
                    .unwrap_or_else(|| "unavailable".to_owned());
                println!("command: {} {}", plan.program, plan.args.join(" "));
                println!("binary: {version}");
            } else {
                println!("lifecycle: operator-managed or intentionally experimental");
            }
            Ok(())
        }
        ConnectCommand::Start { experimental } => {
            let mut config =
                config.context("no connection setup found; run codexpilot setup first")?;
            if config.provider == "quick-tunnel" {
                if !experimental {
                    bail!("Quick Tunnel is experimental; repeat with connect start --experimental");
                }
                let args = [
                    "tunnel".to_owned(),
                    "quick-start".to_owned(),
                    format!("http://{}", config.bind),
                ];
                return spawn_connection("cloudflared", &args, &mut config, &path).await;
            }
            let plan = config
                .start_plan()?
                .context("this provider has no CodexPilot-managed start action")?;
            if plan.program == "cloudflared" {
                spawn_connection(plan.program, &plan.args, &mut config, &path).await
            } else {
                run_fixed_owned(plan.program, &plan.args).await
            }
        }
        ConnectCommand::Stop => {
            let mut config = config.context("no connection setup found")?;
            if let Some(pid) = config.pid {
                stop_pid(pid).await?;
                config.pid = None;
                connection_setup::save(&path, &config)?;
                println!("connection stopped");
                return Ok(());
            }
            let plan = config
                .stop_plan()?
                .context("this provider has no CodexPilot-managed stop action")?;
            run_fixed_owned(plan.program, &plan.args).await
        }
    }
}

async fn run_fixed_owned(program: &str, args: &[String]) -> Result<()> {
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

async fn spawn_connection(
    program: &str,
    args: &[String],
    config: &mut ConnectionConfig,
    path: &Path,
) -> Result<()> {
    let child = tokio::process::Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("start {program}"))?;
    let pid = child.id().context("provider process has no process id")?;
    config.pid = Some(pid);
    connection_setup::save(path, config)?;
    println!("connection started (pid {pid})");
    Ok(())
}

async fn stop_pid(pid: u32) -> Result<()> {
    #[cfg(windows)]
    let status = tokio::process::Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .status()
        .await?;
    #[cfg(not(windows))]
    let status = tokio::process::Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .await?;
    if !status.success() {
        bail!("provider process stop failed with {status}");
    }
    Ok(())
}

async fn print_pairing_code(rotate: bool, qr: bool, svg_path: Option<&Path>) -> Result<()> {
    let response = local_pairing_request(if rotate {
        "pairing.rotate"
    } else {
        "pairing.get"
    })
    .await?;
    let code = response["code"]
        .as_str()
        .context("local service returned no active pairing challenge")?;
    println!("Pairing code (local operator only): {code}");
    if qr || svg_path.is_some() {
        let endpoint = verified_pairing_endpoint()?;
        let payload = format!("{}/#pair={code}", endpoint.trim_end_matches('/'));
        if let Some(path) = svg_path {
            let qr = QrCode::with_error_correction_level(payload.as_bytes(), EcLevel::M)?;
            fs::write(path, qr.render::<svg::Color>().build())?;
            println!("Pairing QR SVG: {}", path.display());
        } else {
            let qr = QrCode::with_error_correction_level(payload.as_bytes(), EcLevel::M)?;
            println!(
                "{}",
                qr.render::<unicode::Dense1x2>().quiet_zone(true).build()
            );
        }
        println!("Pairing URL: {payload}");
    }
    if let Some(expires) = response["expiresAt"].as_i64() {
        println!("Expires at (unix): {expires}");
    }
    Ok(())
}

async fn local_pairing_request(method: &str) -> Result<Value> {
    #[cfg(unix)]
    {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::UnixStream;
        let path = std::env::var_os("CODEXPILOT_CONFIG")
            .map(PathBuf::from)
            .or_else(default_config_path)
            .context("configuration path unavailable")?
            .with_file_name("codexpilot-management.sock");
        let mut stream = UnixStream::connect(&path)
            .await
            .with_context(|| format!("connect local management socket {}", path.display()))?;
        stream
            .write_all(format!("{{\"method\":\"{method}\"}}\n").as_bytes())
            .await?;
        let mut response = String::new();
        stream.read_to_string(&mut response).await?;
        let value: Value = serde_json::from_str(&response)?;
        if let Some(error) = value["error"].as_str() {
            bail!("{error}");
        }
        Ok(value)
    }
    #[cfg(not(unix))]
    {
        let _ = method;
        bail!("local pairing management is unavailable on this build")
    }
}

fn verified_pairing_endpoint() -> Result<String> {
    if let Some(endpoint) = std::env::var_os("CODEXPILOT_PAIRING_ENDPOINT") {
        let endpoint = endpoint.to_string_lossy().to_string();
        if endpoint.starts_with("https://") {
            return Ok(endpoint);
        }
    }
    let path = connection_config_path()?;
    if let Some(config) = connection_setup::load(&path)? {
        if let Some(endpoint) = config.endpoint {
            if endpoint.starts_with("https://") {
                return Ok(endpoint);
            }
        }
    }
    bail!("no verified HTTPS endpoint is configured; set CODEXPILOT_PAIRING_ENDPOINT or configure a connection provider")
}
