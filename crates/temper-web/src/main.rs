//! Temper's web server. It has no login, so whatever can reach the port has
//! the whole Collection (see docs/adr/0004).

mod edit;
mod editor;
mod guard;
mod import;
mod pages;
mod render;
mod routes;
mod selection;

use std::error::Error;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use routes::App;
use temper_core::{safety, startup};
use tokio::signal::unix::{SignalKind, signal};

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("temper-web: {e}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn Error>> {
    let data_dir = PathBuf::from(env_or("TEMPER_DATA_DIR", "/data")?);
    let listen = env_or("TEMPER_LISTEN", "0.0.0.0:8080")?;
    let listen: SocketAddr = listen
        .parse()
        .map_err(|_| format!("TEMPER_LISTEN should look like 0.0.0.0:8080, not “{listen}”"))?;

    let hosts = env_or("TEMPER_HOSTS", "")?;
    let hosts = hosts
        .split(',')
        .map(|h| h.trim().to_ascii_lowercase())
        .filter(|h| !h.is_empty())
        .collect();

    let opened = startup::open_or_create(&data_dir)?;
    if opened.created {
        eprintln!("created a new Collection in {}", data_dir.display());
    }
    for risk in safety::check(&data_dir) {
        eprintln!("warning: {}", risk.describe());
    }

    let app = App::new(opened.collection, &data_dir);
    let backups = app.clone();
    tokio::spawn(async move {
        // Hourly, so a day's snapshot is taken soon after the day starts, and
        // one that failed is tried again. The first tick is immediate.
        let mut hourly = tokio::time::interval(Duration::from_secs(60 * 60));
        loop {
            hourly.tick().await;
            let app = backups.clone();
            if let Err(e) = tokio::task::spawn_blocking(move || app.back_up()).await {
                eprintln!("error: a backup stopped: {e}");
            }
        }
    });

    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .map_err(|e| format!("couldn't listen on {listen}: {e}"))?;
    eprintln!("listening on http://{}", listener.local_addr()?);

    // Without a handler the process ignores SIGTERM when it's PID 1, as it is
    // in a container, and `docker stop` has to kill it.
    let mut terminate = signal(SignalKind::terminate())?;
    axum::serve(listener, routes::router(app, hosts))
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = terminate.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
        })
        .await?;
    Ok(())
}

fn env_or(name: &str, default: &str) -> Result<String, String> {
    match std::env::var(name) {
        Ok(value) if !value.is_empty() => Ok(value),
        Ok(_) | Err(std::env::VarError::NotPresent) => Ok(default.to_string()),
        Err(std::env::VarError::NotUnicode(_)) => Err(format!("{name} isn't valid UTF-8")),
    }
}
