use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use codexpilot::{is_server_request, relevant_event, Client};
use serde_json::Value;
use std::{net::SocketAddr, path::PathBuf};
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
    Status { thread: String },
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
        Command::Status { thread } => output(&client.read(&thread).await?),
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
    }
    Ok(())
}
