//! Small chrome helpers that match the web UI's grouped, flat toolbar and vector icons.
//!
//! The web UI draws its controls from a handful of grouped panels: transparent buttons that
//! only gain a surface on hover, a single-pixel group outline, and inline SVG-ish glyphs. The
//! aether widgets are slightly heavier, so the canvas chrome uses these helpers instead.

use aether_components::{Theme, Tone, Weight};
use egui::{
    Color32, CornerRadius, Frame, Margin, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2,
};

/// Glyphs drawn by [`icon_button`]. Vector shapes keep the toolbar independent of whichever
/// Unicode ranges the embedded fonts happen to cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Icon {
    /// A plus sign.
    Plus,
    /// Two overlapping squares, for related canvases.
    Link,
    /// An arrow pointing into a tray, for export.
    Download,
    /// An arrow pointing out of a tray, for import.
    Upload,
    /// A waste bin.
    Trash,
    /// A pencil.
    Pencil,
    /// An arrow pointing out of a window.
    Open,
    /// A diagonal cross.
    Close,
    /// A lower-case i in a circle.
    Info,
    /// An arrow into a box, for drill-down.
    Dive,
}

/// A rounded group of controls, the canvas analogue of the web UI's `.group`.
pub(crate) fn group<R>(ui: &mut Ui, theme: &Theme, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = &theme.palette;
    Frame::new()
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(4, 4))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(2.0, 0.0);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                add(ui)
            })
            .inner
        })
        .inner
}

/// A transparent button that gains a surface on hover, used inside toolbar groups.
pub(crate) fn flat_button(
    ui: &mut Ui,
    theme: &Theme,
    label: &str,
    active: bool,
    tone: Tone,
    shortcut: Option<&str>,
) -> Response {
    flat_button_enabled(ui, theme, label, true, active, tone, shortcut)
}

/// [`flat_button`] with an explicit enabled state, for undo/redo history.
pub(crate) fn flat_button_enabled(
    ui: &mut Ui,
    theme: &Theme,
    label: &str,
    enabled: bool,
    active: bool,
    tone: Tone,
    shortcut: Option<&str>,
) -> Response {
    let p = &theme.palette;
    let font = Weight::Medium.font(theme.type_scale.body);
    let text_color = if !enabled {
        p.fg_faint
    } else if active {
        p.accent_fg
    } else {
        match tone {
            Tone::Neutral => p.fg,
            other => other.color(p),
        }
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), text_color);
    let sc_galley = shortcut.map(|sc| {
        ui.painter().layout_no_wrap(
            sc.to_owned(),
            Weight::Regular.font(theme.type_scale.status),
            if active { p.accent_fg } else { p.fg_dim },
        )
    });
    let pad = Vec2::new(9.0, 4.0);
    let sc_w = sc_galley.as_ref().map_or(0.0, |g| g.size().x + 6.0);
    let size = Vec2::new(
        galley.size().x + sc_w + pad.x * 2.0,
        (galley.size().y + pad.y * 2.0).max(28.0),
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let radius = CornerRadius::same(6);
        if enabled && active {
            painter.rect_filled(rect, radius, p.accent);
        } else if enabled && response.hovered() {
            painter.rect_filled(rect, radius, p.surface_alt);
        }
        let text = if !enabled {
            p.fg_faint
        } else if active {
            p.accent_fg
        } else if response.hovered() {
            p.fg_bright
        } else {
            text_color
        };
        let width = galley.size().x;
        let y = rect.center().y;
        let x = rect.left() + pad.x;
        if text == text_color {
            painter.galley(
                Pos2::new(x, y - galley.size().y * 0.5),
                galley,
                Color32::PLACEHOLDER,
            );
        } else {
            painter.galley(
                Pos2::new(x, y - galley.size().y * 0.5),
                ui.painter().layout_no_wrap(label.to_owned(), font, text),
                Color32::PLACEHOLDER,
            );
        }
        if let Some(sg) = sc_galley {
            painter.galley(
                Pos2::new(x + width + 6.0, y - sg.size().y * 0.5),
                sg,
                Color32::PLACEHOLDER,
            );
        }
    }

    response
}

/// A flat square icon button; the glyph is drawn inset in a 28-point hit target.
pub(crate) fn icon_button(ui: &mut Ui, theme: &Theme, icon: Icon, tip: &str) -> Response {
    icon_button_sized(ui, theme, icon, tip, 28.0)
}

/// An icon button at a custom target size, for board headers and dock tabs.
pub(crate) fn icon_button_sized(
    ui: &mut Ui,
    theme: &Theme,
    icon: Icon,
    tip: &str,
    size: f32,
) -> Response {
    let p = &theme.palette;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if response.hovered() {
            painter.rect_filled(rect, CornerRadius::same(4), p.surface_alt);
        }
        let color = if response.hovered() {
            p.fg_bright
        } else {
            p.fg_dim
        };
        draw_icon(painter, icon, rect.shrink(size * 0.26), color, 1.35);
    }
    response.on_hover_text(tip)
}

/// Dim the canvas behind a modal, like a web dialog's `::backdrop`.
pub(crate) fn modal_scrim(ctx: &egui::Context) {
    let rect = ctx.content_rect();
    let layer = egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("canvas_modal_scrim_paint"),
    );
    ctx.layer_painter(layer)
        .rect_filled(rect, 0.0, Color32::from_black_alpha(0x99));
    egui::Area::new(egui::Id::unique("canvas_modal_scrim"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            let (rect, _) =
                ui.allocate_exact_size(rect.size(), Sense::click_and_drag());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::TRANSPARENT);
        });
}

/// A badge whose lettering scales with the canvas camera.
pub(crate) fn badge_pill_sized(
    ui: &mut Ui,
    theme: &Theme,
    text: &str,
    color: Color32,
    font_size: f32,
) {
    let p = &theme.palette;
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), Weight::Bold.font(font_size), color);
    let pad = Vec2::new(5.0, 1.5);
    let (rect, _) = ui.allocate_exact_size(galley.size() + pad * 2.0, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(3), p.surface_alt);
    painter.galley(
        Pos2::new(rect.left() + pad.x, rect.center().y - galley.size().y * 0.5),
        galley,
        Color32::PLACEHOLDER,
    );
}

fn draw_icon(painter: &egui::Painter, icon: Icon, rect: Rect, color: Color32, width: f32) {
    let s = rect.width().min(rect.height());
    let o = Vec2::new(rect.left(), rect.top());
    let pt = |x: f32, y: f32| Pos2::new(o.x + x * s, o.y + y * s);
    let stroke = Stroke::new(width, color);
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([pt(a.0, a.1), pt(b.0, b.1)], stroke);
    };
    match icon {
        Icon::Plus => {
            line((0.16, 0.5), (0.84, 0.5));
            line((0.5, 0.16), (0.5, 0.84));
        }
        Icon::Link => {
            let r1 = Rect::from_min_max(pt(0.08, 0.28), pt(0.58, 0.78));
            let r2 = Rect::from_min_max(pt(0.42, 0.22), pt(0.92, 0.72));
            painter.rect_stroke(
                r1,
                CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.rect_stroke(
                r2,
                CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        Icon::Download | Icon::Upload => {
            if icon == Icon::Download {
                line((0.5, 0.12), (0.5, 0.58));
                line((0.3, 0.4), (0.5, 0.6));
                line((0.7, 0.4), (0.5, 0.6));
            } else {
                line((0.5, 0.64), (0.5, 0.18));
                line((0.3, 0.4), (0.5, 0.2));
                line((0.7, 0.4), (0.5, 0.2));
            }
            line((0.18, 0.72), (0.18, 0.88));
            line((0.18, 0.88), (0.82, 0.88));
            line((0.82, 0.88), (0.82, 0.72));
        }
        Icon::Trash => {
            line((0.16, 0.26), (0.84, 0.26));
            line((0.4, 0.26), (0.4, 0.16));
            line((0.4, 0.16), (0.6, 0.16));
            line((0.6, 0.16), (0.6, 0.26));
            painter.rect_stroke(
                Rect::from_min_max(pt(0.26, 0.3), pt(0.74, 0.88)),
                CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            line((0.44, 0.42), (0.44, 0.74));
            line((0.56, 0.42), (0.56, 0.74));
        }
        Icon::Pencil => {
            line((0.2, 0.8), (0.72, 0.28));
            line((0.72, 0.28), (0.8, 0.36));
            line((0.8, 0.36), (0.28, 0.88));
            line((0.28, 0.88), (0.14, 0.86));
            line((0.14, 0.86), (0.2, 0.8));
        }
        Icon::Close => {
            line((0.24, 0.24), (0.76, 0.76));
            line((0.76, 0.24), (0.24, 0.76));
        }
        Icon::Open => {
            line((0.55, 0.18), (0.82, 0.18));
            line((0.82, 0.18), (0.82, 0.45));
            line((0.82, 0.18), (0.4, 0.6));
            line((0.43, 0.28), (0.18, 0.28));
            line((0.18, 0.28), (0.18, 0.82));
            line((0.18, 0.82), (0.72, 0.82));
            line((0.72, 0.82), (0.72, 0.57));
        }
        Icon::Info => {
            painter.circle_stroke(pt(0.5, 0.5), 0.34 * s, stroke);
            painter.circle_filled(pt(0.5, 0.34), width * 0.8, color);
            line((0.5, 0.46), (0.5, 0.7));
        }
        Icon::Dive => {
            line((0.5, 0.16), (0.5, 0.58));
            line((0.3, 0.44), (0.5, 0.64));
            line((0.7, 0.44), (0.5, 0.64));
            painter.rect_stroke(
                Rect::from_min_max(pt(0.18, 0.7), pt(0.82, 0.88)),
                CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
        }
    }
}
