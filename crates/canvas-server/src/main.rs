//! The `canvas-server` binary.

use std::net::SocketAddr;
use std::path::PathBuf;

use canvas_server::{CanvasAppState, ServerConfig, build_router};
use clap::Parser;
use tokio::net::TcpListener;

#[derive(Debug, Parser)]
#[command(name = "canvas-server", about = "HTTP, SSE, and WebSocket server for agent-canvas.")]
struct Args {
    /// Port to listen on.
    #[arg(long, env = "CANVAS_PORT", default_value_t = 4477)]
    port: u16,

    /// Host address to bind to.
    #[arg(long, env = "CANVAS_HOST", default_value = "127.0.0.1")]
    host: String,

    /// Directory holding `<id>.json` canvas files.
    #[arg(long, env = "CANVAS_DATA_DIR")]
    data_dir: Option<PathBuf>,

    /// Path to `ui-events.json`.
    #[arg(long, env = "CANVAS_EVENTS_FILE")]
    events_file: Option<PathBuf>,

    /// Directory holding `<sha256>.png` rendered board snapshots.
    #[arg(long, env = "CANVAS_CACHE_DIR")]
    cache_dir: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();

    let args = Args::parse();
    let root_dir = std::env::current_dir()?;
    let data_dir = args
        .data_dir
        .unwrap_or_else(|| root_dir.join("data").join("canvases"));
    let data_parent = data_dir
        .parent()
        .map_or_else(|| root_dir.join("data"), std::path::Path::to_path_buf);
    let events_file = args
        .events_file
        .unwrap_or_else(|| data_parent.join("ui-events.json"));
    let cache_dir = args
        .cache_dir
        .unwrap_or_else(|| data_parent.join("cache"));

    let addr: SocketAddr = format!("{}:{}", args.host, args.port).parse()?;
    let listener = TcpListener::bind(addr).await?;
    let actual_addr = listener.local_addr()?;
    let base_url = format!("http://{actual_addr}");

    let state = CanvasAppState::open(ServerConfig {
        data_dir: data_dir.clone(),
        events_file,
        cache_dir,
        root_dir,
        base_url: base_url.clone(),
    })?;

    let renderer = state.renderer.clone();
    let router = build_router(state);

    tracing::info!(
        url = %base_url,
        data_dir = %data_dir.display(),
        "Agent Canvas server listening"
    );

    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    renderer.shutdown().await;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
}
