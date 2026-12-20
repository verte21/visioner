use c4_layout::{Point, Rect};
use rune_motion::{AnimationStore, NodeId, Spring, Vec2, prop};
use serde::{Deserialize, Serialize};

const CAMERA_NODE: NodeId = NodeId(1);
const MIN_ZOOM: f32 = 0.22;
const MAX_ZOOM: f32 = 4.80;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CanvasInsets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Default for CanvasInsets {
    fn default() -> Self {
        Self {
            top: 52.0,
            right: 28.0,
            bottom: 58.0,
            left: 28.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraPose {
    pub pan: Point,
    pub zoom: f32,
}

pub struct SpringCamera {
    store: AnimationStore,
    clock_s: f64,
    target_pan: Point,
    target_zoom: f32,
}

impl SpringCamera {
    pub fn new() -> Self {
        let mut store = AnimationStore::new();
        store.set(CAMERA_NODE, prop::OFFSET, Vec2::new(0.0, 0.0));
        store.set(CAMERA_NODE, prop::SCALE, 1.0f32);
        Self {
            store,
            clock_s: 0.0,
            target_pan: Point::new(0.0, 0.0),
            target_zoom: 1.0,
        }
    }

    pub fn pose(&self) -> CameraPose {
        let pos = self
            .store
            .get(CAMERA_NODE, prop::OFFSET)
            .unwrap_or(Vec2::new(0.0, 0.0));
        let zoom = self
            .store
            .get(CAMERA_NODE, prop::SCALE)
            .unwrap_or(1.0)
            .clamp(MIN_ZOOM, MAX_ZOOM);
        CameraPose {
            pan: Point::new(pos.x, pos.y),
            zoom,
        }
    }

    pub fn target_zoom(&self) -> f32 {
        self.target_zoom
    }

    pub fn is_animating(&self) -> bool {
        self.store.running()
    }

    pub fn advance(&mut self, dt_seconds: f64) {
        self.clock_s += dt_seconds.max(0.0);
        self.store.tick_at(self.clock_s);
    }

    pub fn snap_to_bounds(&mut self, world_bounds: Rect, viewport: (f32, f32)) {
        self.snap_to_bounds_with_insets(world_bounds, viewport, CanvasInsets::default());
    }

    pub fn snap_to_bounds_with_insets(
        &mut self,
        world_bounds: Rect,
        viewport: (f32, f32),
        insets: CanvasInsets,
    ) {
        let fit = compute_fit_pose(world_bounds, viewport, insets);
        self.set_pose(fit);
    }

    pub fn set_pose(&mut self, pose: CameraPose) {
        let clamped_zoom = pose.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.target_pan = pose.pan;
        self.target_zoom = clamped_zoom;
        self.store
            .set(CAMERA_NODE, prop::OFFSET, Vec2::new(pose.pan.x, pose.pan.y));
        self.store.set(CAMERA_NODE, prop::SCALE, clamped_zoom);
    }

    pub fn fit_bounds(&mut self, world_bounds: Rect, viewport: (f32, f32), spring: Spring) {
        self.fit_bounds_with_insets(world_bounds, viewport, CanvasInsets::default(), spring);
    }

    pub fn fit_bounds_with_insets(
        &mut self,
        world_bounds: Rect,
        viewport: (f32, f32),
        insets: CanvasInsets,
        spring: Spring,
    ) {
        let fit = compute_fit_pose(world_bounds, viewport, insets);
        self.animate_to(fit.pan, fit.zoom, spring);
    }

    pub fn animate_to(&mut self, pan: Point, zoom: f32, spring: Spring) {
        let clamped_zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.target_pan = pan;
        self.target_zoom = clamped_zoom;
        self.store
            .animate(CAMERA_NODE, prop::OFFSET, Vec2::new(pan.x, pan.y), spring);
        self.store
            .animate(CAMERA_NODE, prop::SCALE, clamped_zoom, spring);
    }

    pub fn pan_by_screen_delta(&mut self, dx: f32, dy: f32) {
        let current = self.pose();
        let next_pan = Point::new(current.pan.x + dx, current.pan.y + dy);
        self.target_pan = next_pan;
        self.store
            .set(CAMERA_NODE, prop::OFFSET, Vec2::new(next_pan.x, next_pan.y));
    }

    pub fn zoom_around_screen_point(
        &mut self,
        factor: f32,
        cursor_screen: Point,
        spring: Spring,
    ) {
        let anchor_pan = self.target_pan;
        let anchor_zoom = self.target_zoom.max(1e-4);
        let next_zoom = (self.target_zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let world_x = (cursor_screen.x - anchor_pan.x) / anchor_zoom;
        let world_y = (cursor_screen.y - anchor_pan.y) / anchor_zoom;
        let next_pan = Point::new(
            cursor_screen.x - world_x * next_zoom,
            cursor_screen.y - world_y * next_zoom,
        );
        self.animate_to(next_pan, next_zoom, spring);
    }

    pub fn zoom_immediate_around_screen_point(&mut self, factor: f32, cursor_screen: Point) {
        let current = self.pose();
        let next_zoom = (current.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let world_x = (cursor_screen.x - current.pan.x) / current.zoom.max(1e-4);
        let world_y = (cursor_screen.y - current.pan.y) / current.zoom.max(1e-4);
        let next_pan = Point::new(
            cursor_screen.x - world_x * next_zoom,
            cursor_screen.y - world_y * next_zoom,
        );
        self.set_pose(CameraPose {
            pan: next_pan,
            zoom: next_zoom,
        });
    }

    pub fn world_to_screen(&self, pt: Point) -> Point {
        let p = self.pose();
        Point::new(pt.x * p.zoom + p.pan.x, pt.y * p.zoom + p.pan.y)
    }

    pub fn screen_to_world(&self, pt: Point) -> Point {
        let p = self.pose();
        Point::new(
            (pt.x - p.pan.x) / p.zoom.max(1e-4),
            (pt.y - p.pan.y) / p.zoom.max(1e-4),
        )
    }

    pub fn world_rect_to_screen(&self, rect: Rect) -> Rect {
        let p = self.pose();
        Rect::new(
            rect.x * p.zoom + p.pan.x,
            rect.y * p.zoom + p.pan.y,
            rect.width * p.zoom,
            rect.height * p.zoom,
        )
    }
}

impl Default for SpringCamera {
    fn default() -> Self {
        Self::new()
    }
}

pub fn compute_fit_pose(
    world_bounds: Rect,
    viewport: (f32, f32),
    insets: CanvasInsets,
) -> CameraPose {
    let vp_w = viewport.0.max(240.0);
    let vp_h = viewport.1.max(180.0);
    let avail_w = (vp_w - insets.left - insets.right - 8.0).max(96.0);
    let avail_h = (vp_h - insets.top - insets.bottom - 8.0).max(80.0);
    let scale_x = avail_w / world_bounds.width.max(1.0);
    let scale_y = avail_h / world_bounds.height.max(1.0);
    let zoom = scale_x.min(scale_y).clamp(0.32, 1.45);
    let center = world_bounds.center();
    let safe_cx = if insets.left + insets.right < vp_w {
        insets.left + (vp_w - insets.left - insets.right) * 0.5
    } else {
        vp_w * 0.5
    };
    let safe_cy = if insets.top + insets.bottom < vp_h {
        insets.top + (vp_h - insets.top - insets.bottom) * 0.5
    } else {
        vp_h * 0.5
    };
    let pan = Point::new(safe_cx - center.x * zoom, safe_cy - center.y * zoom);
    CameraPose { pan, zoom }
}
