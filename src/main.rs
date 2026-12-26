//! localhost123: local mail and shift scheduling, used through a web browser.
mod auth;
mod bonuses;
mod error;
mod groups;
mod mail;
mod schedule;
mod smtp;
mod store;
mod taxes;
#[cfg(test)]
mod tests;
mod util;
mod wages;
mod web;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

/// Limits simultaneous password hashing.
pub static HASHING: Semaphore = Semaphore::const_new(4);

pub struct Shared {
    pub store: store::Store,
    pub throttle: auth::Throttle,
    /// Where SMTP listens, or "off". Shown in the settings.
    pub smtp: String,
}
pub type App = Arc<Shared>;

const HELP: &str = "\
localhost123: local mail and shift scheduling

Usage: localhost123 [options]
  --http ADDRESS   web interface address (default 0.0.0.0:8080)
  --smtp ADDRESS   SMTP address, or \"off\" (default 0.0.0.0:2525)
  --data FOLDER    where everything is stored (default: the user's app data folder)
  --help           show this text";

struct Options {
    http: String,
    smtp: String,
    data: PathBuf,
}

fn default_data() -> PathBuf {
    let var = |k| std::env::var_os(k).map(PathBuf::from);
    var("LOCALAPPDATA")
        .or_else(|| var("XDG_DATA_HOME"))
        .or_else(|| var("HOME").map(|h| h.join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("localhost123")
}

fn options() -> Result<Options, String> {
    let mut o = Options { http: "0.0.0.0:8080".into(), smtp: "0.0.0.0:2525".into(), data: default_data() };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--help" || a == "-h" {
            println!("{HELP}");
            std::process::exit(0);
        }
        let mut value = || args.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--http" => o.http = value()?,
            "--smtp" => o.smtp = value()?,
            "--data" => o.data = value()?.into(),
            _ => return Err(format!("unknown option {a}\n\n{HELP}")),
        }
    }
    Ok(o)
}

async fn listen(address: &str, what: &str) -> Result<TcpListener, String> {
    TcpListener::bind(address).await.map_err(|e| format!("can't open {address} for {what}: {e}"))
}

/// Creates the data folder. Mail in it is readable, so on Linux a new folder is
/// closed to the other accounts of the computer.
fn create_data(folder: &Path) -> std::io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.recursive(true).create(folder)
}

/// Waits for Ctrl+C, or on Linux for the signal systemd stops programs with.
async fn stopped() {
    #[cfg(unix)]
    if let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        tokio::select! {
            _ = term.recv() => return,
            _ = tokio::signal::ctrl_c() => return,
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

async fn start() -> Result<(), String> {
    let o = options()?;
    create_data(&o.data).map_err(|e| format!("can't create {}: {e}", o.data.display()))?;
    let file = o.data.join("localhost123.redb");
    let store = store::Store::open(&file).map_err(|_| format!("can't open {}. Is localhost123 already running?", file.display()))?;
    let http = listen(&o.http, "the web interface").await?;
    let smtp = match o.smtp.as_str() {
        "off" => None,
        a => Some(listen(a, "SMTP").await?),
    };
    let app: App = Arc::new(Shared { store, throttle: Default::default(), smtp: o.smtp.clone() });

    let port = http.local_addr().map(|a| a.port()).unwrap_or(0);
    println!("Web interface  http://localhost:{port}  (listening on {})", o.http);
    println!("SMTP           {}", o.smtp);
    println!("Data           {}", file.display());
    println!("Press Ctrl+C to stop.");

    if let Some(l) = smtp {
        tokio::spawn(smtp::serve(l, app.clone()));
    }
    let service = web::router(app).into_make_service_with_connect_info::<SocketAddr>();
    // Every change is committed to disk before it is confirmed, so stopping
    // without waiting for open connections loses nothing.
    tokio::select! {
        r = axum::serve(http, service) => r.map_err(|e| e.to_string()),
        _ = stopped() => Ok(println!("Stopped.")),
    }
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    match start().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("localhost123: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
