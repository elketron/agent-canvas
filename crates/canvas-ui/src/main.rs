//! Standalone native egui viewer binary for `agent-canvas`.

use std::path::PathBuf;

use aether_components::{AppView, Theme};
use canvas_ui::{CanvasAppView, ClientConfig, ServerUrl};
use clap::Parser;
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(name = "canvas-ui", about = "Native egui viewer for Agent Canvas.")]
struct Args {
    /// Target `canvas-server` HTTP URL.
    #[arg(long, env = "CANVAS_URL", default_value = "http://127.0.0.1:4477")]
    url: String,

    /// Initial canvas id to open.
    #[arg(long)]
    canvas: Option<String>,

    /// Session workspace id to scope to.
    #[arg(long, env = "OPENCODE_SESSION_ID")]
    session: Option<String>,

    /// Do not auto-start `canvas-server` when `--url` is not reachable.
    #[arg(long)]
    no_auto_start: bool,

    /// Working directory for auto-started `canvas-server`.
    #[arg(long)]
    root: Option<PathBuf>,
}

struct ViewerShell {
    view: CanvasAppView,
    title: String,
    focused: bool,
}

impl eframe::App for ViewerShell {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let focused = ctx.input(|i| i.focused);
        if focused && !self.focused {
            self.view.refresh();
        }
        self.focused = focused;

        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ui, |ui| self.view.ui(ui));

        let next_title = self.view.title();
        if next_title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(next_title.to_owned()));
            self.title = next_title.to_owned();
        }
    }
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    let args = Args::parse();
    let server_url = ServerUrl::parse(&args.url).map_err(|e| anyhow::anyhow!(e))?;
    let root_dir = match args.root {
        Some(r) => r,
        None => std::env::current_dir()?,
    };
    let auto_start = !args.no_auto_start && args.url == "http://127.0.0.1:4477";

    let view = CanvasAppView::start(ClientConfig {
        server_url,
        auto_start,
        root_dir,
        initial_canvas: args.canvas,
        initial_session: args.session,
    })?;

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 920.0])
            .with_title("Agent Canvas"),
        ..Default::default()
    };

    eframe::run_native(
        "agent-canvas",
        options,
        Box::new(move |cc| {
            Theme::noema().apply(&cc.egui_ctx);
            let title = view.title().to_owned();
            Ok(Box::new(ViewerShell {
                view,
                title,
                focused: true,
            }))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}
