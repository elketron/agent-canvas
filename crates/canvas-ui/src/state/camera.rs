//! 2D infinite canvas camera with smooth animated transitions, fit, and board focus.

use egui::{Pos2, Rect, Vec2};

const MIN_ZOOM: f32 = 0.05;
const MAX_ZOOM: f32 = 4.0;
const FOCUS_MAX_K: f32 = 1.4;

/// Camera transform mapping world coordinates `(wx, wy)` -> screen `Pos2(wx * k + x, wy * k + y)`.
#[derive(Debug, Clone)]
pub struct Camera {
    /// Screen X offset of world origin.
    pub x: f32,
    /// Screen Y offset of world origin.
    pub y: f32,
    /// Zoom scale factor.
    pub k: f32,
    anim: Option<CameraAnim>,
}

#[derive(Debug, Clone)]
struct CameraAnim {
    start_x: f32,
    start_y: f32,
    start_k: f32,
    target_x: f32,
    target_y: f32,
    target_k: f32,
    started_at: f64,
    duration_secs: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            x: 60.0,
            y: 90.0,
            k: 1.0,
            anim: None,
        }
    }
}

impl Camera {
    /// Snapshot current `(x, y, k)` tuple.
    #[must_use]
    pub const fn snapshot(&self) -> (f32, f32, f32) {
        (self.x, self.y, self.k)
    }

    /// Restore `(x, y, k)` immediately without animation.
    pub fn restore(&mut self, snap: (f32, f32, f32)) {
        self.anim = None;
        self.x = snap.0;
        self.y = snap.1;
        self.k = snap.2.clamp(MIN_ZOOM, MAX_ZOOM);
    }

    /// Convert a screen position into world coordinates.
    #[must_use]
    pub fn to_world(&self, screen: Pos2) -> Pos2 {
        Pos2::new((screen.x - self.x) / self.k, (screen.y - self.y) / self.k)
    }

    /// Convert a world position into screen coordinates.
    #[must_use]
    pub fn to_screen(&self, world: Pos2) -> Pos2 {
        Pos2::new(world.x * self.k + self.x, world.y * self.k + self.y)
    }

    /// Convert a world rectangle into screen coordinates.
    #[must_use]
    pub fn rect_to_screen(&self, world_rect: Rect) -> Rect {
        Rect::from_min_size(
            self.to_screen(world_rect.min),
            world_rect.size() * self.k,
        )
    }

    /// Pan immediately by screen-pixel delta.
    pub fn pan_by(&mut self, delta: Vec2) {
        self.anim = None;
        self.x += delta.x;
        self.y += delta.y;
    }

    /// Zoom around a screen-space pivot point.
    pub fn zoom_at(&mut self, pivot: Pos2, factor: f32) {
        self.anim = None;
        let next_k = (self.k * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let ratio = next_k / self.k;
        self.x = pivot.x - (pivot.x - self.x) * ratio;
        self.y = pivot.y - (pivot.y - self.y) * ratio;
        self.k = next_k;
    }

    /// Animate smoothly to target camera parameters.
    pub fn animate_to(&mut self, target: (f32, f32, f32), now_secs: f64, duration_secs: f64) {
        self.anim = Some(CameraAnim {
            start_x: self.x,
            start_y: self.y,
            start_k: self.k,
            target_x: target.0,
            target_y: target.1,
            target_k: target.2.clamp(MIN_ZOOM, MAX_ZOOM),
            started_at: now_secs,
            duration_secs: duration_secs.max(0.01),
        });
    }

    /// Advance ongoing animation; returns `true` if still animating.
    pub fn step(&mut self, ctx: &egui::Context) -> bool {
        let Some(ref a) = self.anim else {
            return false;
        };
        let now = ctx.input(|i| i.time);
        let p = ((now - a.started_at) / a.duration_secs).clamp(0.0, 1.0);
        #[allow(clippy::cast_possible_truncation)]
        let e = (1.0 - (1.0 - p).powi(3)) as f32;
        self.x = a.start_x + (a.target_x - a.start_x) * e;
        self.y = a.start_y + (a.target_y - a.start_y) * e;
        self.k = a.start_k + (a.target_k - a.start_k) * e;
        if p >= 1.0 {
            self.anim = None;
            false
        } else {
            ctx.request_repaint();
            true
        }
    }

    /// Compute camera target fitting `boxes` cleanly inside `visible_rect`.
    #[must_use]
    pub fn target_for_fit(boxes: &[Rect], visible_rect: Rect) -> (f32, f32, f32) {
        if boxes.is_empty() {
            return (visible_rect.left() + 40.0, visible_rect.top() + 40.0, 1.0);
        }
        let mut bounds = boxes[0];
        for r in &boxes[1..] {
            bounds = bounds.union(*r);
        }
        let pad_w = (visible_rect.width() - 72.0).max(120.0);
        let pad_h = (visible_rect.height() - 72.0).max(120.0);
        let k = (pad_w / bounds.width().max(1.0))
            .min(pad_h / bounds.height().max(1.0))
            .min(1.08)
            .clamp(MIN_ZOOM, MAX_ZOOM);
        let x = visible_rect.center().x - bounds.center().x * k;
        let y = visible_rect.center().y - bounds.center().y * k;
        (x, y, k)
    }

    /// Fit a screen-space selection, allowing the full interactive zoom range.
    #[must_use]
    pub fn target_for_region(&self, region: Rect, viewport: Rect) -> (f32, f32, f32) {
        let ratio = (viewport.width() / region.width()).min(viewport.height() / region.height());
        let k = (self.k * ratio).clamp(self.k, MAX_ZOOM);
        let center = self.to_world(region.center());
        let origin = viewport.center() - center.to_vec2() * k;
        (origin.x, origin.y, k)
    }

    /// Compute camera target focusing a single board inside `visible_rect` with neighbor context.
    #[must_use]
    pub fn target_for_focus(board_rect: Rect, visible_rect: Rect) -> (f32, f32, f32) {
        let avail_w = (visible_rect.width() * 0.8).max(160.0);
        let avail_h = (visible_rect.height() * 0.8).max(160.0);
        let k = (avail_w / board_rect.width().max(1.0))
            .min(avail_h / board_rect.height().max(1.0))
            .min(FOCUS_MAX_K)
            .clamp(MIN_ZOOM, MAX_ZOOM);
        let x = visible_rect.center().x - board_rect.center().x * k;
        let y = visible_rect.center().y - board_rect.center().y * k;
        (x, y, k)
    }

    /// Compute camera target centering on a diagram node.
    #[must_use]
    pub fn target_for_pan(&self, node_rect: Rect, visible_rect: Rect, zoom: Option<f32>) -> (f32, f32, f32) {
        let k = zoom
            .unwrap_or_else(|| self.k.clamp(0.75, 1.15))
            .clamp(MIN_ZOOM, MAX_ZOOM);
        let x = visible_rect.center().x - node_rect.center().x * k;
        let y = visible_rect.center().y - node_rect.center().y * k;
        (x, y, k)
    }
}
