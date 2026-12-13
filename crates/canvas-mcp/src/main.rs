//! The `canvas-mcp` stdio MCP server binary.

use canvas_mcp::{McpConfig, run_stdio};
use clap::Parser;

#[derive(Debug, Parser)]
#[command(name = "canvas-mcp", about = "Stdio MCP server for agent-canvas.")]
struct Args {
    /// Port of the local canvas-server (used when `CANVAS_URL` is not set).
    #[arg(long, env = "CANVAS_PORT", default_value_t = 4477)]
    port: u16,

    /// Explicit target `canvas-server` URL (disables auto-starting a local server).
    #[arg(long, env = "CANVAS_URL")]
    url: Option<String>,

    /// Default workspace session id when not provided by the MCP host.
    #[arg(long, env = "OPENCODE_SESSION_ID")]
    session_id: Option<String>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .with_writer(std::io::stderr)
        .init();

    let args = Args::parse();
    let root_dir = std::env::current_dir()?;
    let explicit_url = args
        .url
        .as_deref()
        .is_some_and(|u| !u.trim().is_empty());
    let base_url = args
        .url
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| format!("http://127.0.0.1:{}", args.port));
    let env_session = args
        .session_id
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    run_stdio(McpConfig {
        base_url,
        explicit_url,
        root_dir,
        env_session,
    })
    .await?;

    Ok(())
}
