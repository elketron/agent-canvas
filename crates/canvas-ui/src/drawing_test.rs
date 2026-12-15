//! Drive actual egui pointer input and check the resulting server-backed canvas.

use super::{CanvasAppView, ClientConfig, ServerUrl, state::AnnTool};
use aether_components::{AppView, Theme};
use canvas_server::{CanvasAppState, ServerConfig, build_router};
use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2};
use std::time::Duration;

fn frame(view: &mut CanvasAppView, ctx: &Context, events: Vec<Event>, modifiers: Modifiers) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_max(Pos2::ZERO, pos2(1200., 800.))),
        events: std::iter::once(Event::ModifiersChanged(modifiers))
        .chain(events)
        .collect(),
        ..Default::default()
    };
    ctx.run_ui(input, |ui| view.ui(ui)).textures_delta.clear();
}

#[track_caller]
fn wait_for(view: &mut CanvasAppView, ctx: &Context, ready: impl Fn(&CanvasAppView) -> bool) {
    for _ in 0..100 {
        frame(view, ctx, vec![], Modifiers::NONE);
        if ready(view) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("canvas did not receive expected update");
}

fn gesture(view: &mut CanvasAppView, ctx: &Context, start: Pos2, end: Pos2, modifiers: Modifiers) {
    let button = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers,
    };
    frame(
        view,
        ctx,
        vec![Event::PointerMoved(start), button(start, true)],
        modifiers,
    );
    frame(view, ctx, vec![Event::PointerMoved(end)], modifiers);
    frame(view, ctx, vec![button(end, false)], modifiers);
}

fn label(view: &mut CanvasAppView, ctx: &Context, text: &str) {
    frame(view, ctx, vec![Event::Text(text.into())], Modifiers::NONE);
    for pressed in [true, false] {
        frame(
            view,
            ctx,
            vec![Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            Modifiers::NONE,
        );
    }
}

#[test]
fn draw_label_connect_and_annotate() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let rt = tokio::runtime::Runtime::new()?;
    let _guard = rt.enter();
    let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))?;
    let base = format!("http://{}", listener.local_addr()?);
    let state = CanvasAppState::open(ServerConfig {
        data_dir: tmp.path().join("canvases"),
        events_file: tmp.path().join("ui-events.json"),
        cache_dir: tmp.path().join("cache"),
        root_dir: tmp.path().to_path_buf(),
        base_url: base.clone(),
    })?;
    rt.spawn(async move { axum::serve(listener, build_router(state)).await });
    let mut view = CanvasAppView::start(ClientConfig {
        server_url: ServerUrl::parse(&base).map_err(|e| anyhow::anyhow!(e))?,
        auto_start: false,
        root_dir: tmp.path().to_path_buf(),
        initial_canvas: Some("main".into()),
        initial_session: None,
    })?;
    let ctx = Context::default();
    Theme::noema().apply(&ctx);
    wait_for(&mut view, &ctx, |v| v.canvas.is_some());
    view.drawing_boxes = true;
    for (x, name) in [(200., "Left"), (600., "Right")] {
        gesture(&mut view, &ctx, pos2(x + 160., 360.), pos2(x, 260.), Modifiers::NONE);
        wait_for(&mut view, &ctx, |v| v.editor_modal.is_some());
        label(&mut view, &ctx, name);
        assert!(view.editor_modal.is_none());
        frame(&mut view, &ctx, vec![], Modifiers::NONE);
    }
    for x in [280., 680.] {
        gesture(&mut view, &ctx, pos2(x, 310.), pos2(x, 310.), Modifiers::CTRL);
    }
    wait_for(&mut view, &ctx, |v| {
        v.canvas.as_ref().is_some_and(|c| !c.edges.is_empty())
    });
    let canvas = view.canvas.as_ref().unwrap();
    assert_eq!(canvas.nodes[0].title, "Left");
    assert_eq!(canvas.nodes[1].title, "Right");
    assert_eq!(canvas.edges[0].from, canvas.nodes[0].id);
    assert_eq!(canvas.edges[0].to, canvas.nodes[1].id);
    // Start on a box, drag backwards, and verify that the camera moves instead.
    let before = view.camera.snapshot();
    let node_x = canvas.nodes[1].x;
    let region = Rect::from_two_pos(pos2(680., 310.), pos2(180., 110.));
    let center = view.camera.to_world(region.center());
    gesture(&mut view, &ctx, region.max, region.min, Modifiers::SHIFT);
    for _ in 0..20 {
        frame(&mut view, &ctx, vec![], Modifiers::NONE);
    }
    assert!(view.camera.k > before.2);
    assert!(view.camera.to_screen(center).distance(view.visible_canvas_rect().center()) < 1.);
    assert_eq!(view.canvas.as_ref().unwrap().nodes[1].x.to_bits(), node_x.to_bits());
    assert!(view.link_from.is_none() && view.editor_modal.is_none());
    view.camera.restore(before);
    view.set_annotating(true);
    view.ann_tool = AnnTool::Rect;
    frame(&mut view, &ctx, vec![], Modifiers::NONE);
    gesture(&mut view, &ctx, pos2(225., 280.), pos2(315., 340.), Modifiers::NONE);
    wait_for(&mut view, &ctx, |v| v.annot_modal.is_some());
    assert!(view.annot_modal.as_ref().unwrap().is_rect);
    label(&mut view, &ctx, "Check here");
    wait_for(&mut view, &ctx, |v| {
        v.canvas
            .as_ref()
            .and_then(|c| c.annotations.as_ref())
            .is_some_and(|anns| anns[0].text == "Check here")
    });
    gesture(&mut view, &ctx, pos2(270., 300.), pos2(270., 300.), Modifiers::NONE);
    assert_eq!(view.annot_modal.as_ref().unwrap().text, "Check here");
    rt.block_on(async {
        reqwest::Client::new()
            .post(format!("{base}/api/bundles/save"))
            .json(&serde_json::json!({"canvas":"main","file":"viewer","format":"html"}))
            .send()
            .await?
            .error_for_status()
    })?;
    let html = std::fs::read_to_string(tmp.path().join("viewer.html"))?;
    assert!(html.contains("Check here") && html.contains("Left") && html.contains("Right"));
    assert!(html.contains("data-id=") && html.contains("marker-end="));
    Ok(())
}
