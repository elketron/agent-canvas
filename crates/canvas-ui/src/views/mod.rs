//! UI views implemented as modular `impl CanvasAppView` blocks.

pub mod canvas_view;
pub mod chrome;

/// A canvas font size in points, clamped and quantized to half-points.
///
/// Quantizing keeps the egui font atlas from rasterizing a new glyph size on every wheel
/// notch while zooming, which otherwise shows up as stutter and shimmering text.
pub(crate) fn font_px(base: f32, zoom: f32, min: f32, max: f32) -> f32 {
    // Keep the floor low enough that text really scales with the canvas: the web UI uses a
    // CSS transform, so a title at 7% is tiny rather than a readable 8pt label in a 50px card.
    let min = min.min(4.0);
    (base * zoom).clamp(min, max).round()
}
pub mod inspector;
pub mod modals;
pub mod toolbar;
pub mod uml_view;
