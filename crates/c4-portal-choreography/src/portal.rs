use c4_layout::{CubicBezierCurve, Point, Rect, ScopeLayout};
use c4_model::EntityPath;
use serde::{Deserialize, Serialize};

use crate::camera::CameraPose;

const INTERACTIVE_DIVE_DURATION_S: f64 = 0.56;
const INTERACTIVE_ASCEND_DURATION_S: f64 = 0.54;
const GUIDED_DIVE_DURATION_S: f64 = 0.88;
const GUIDED_ASCEND_DURATION_S: f64 = 0.84;
const REDUCED_MOTION_DURATION_S: f64 = 0.14;
const SPRING_OMEGA: f32 = 8.0;
const BASE_LAUNCH_VELOCITY: f32 = 2.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PortalPacing {
    #[default]
    InteractiveExplore,
    GuidedFlowStep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortalTransitionPhase {
    Idle,
    Diving,
    Ascending,
}

pub struct PortalTransition {
    phase: PortalTransitionPhase,
    pacing: PortalPacing,
    elapsed_s: f64,
    duration_s: f64,
    launch_velocity: f32,
    reduced_motion: bool,
    target_path: Option<EntityPath>,
    previous_layout: Option<ScopeLayout>,
    previous_boundary: Option<EntityPath>,
    old_cam_start: CameraPose,
    new_cam_end: CameraPose,
    old_anchor_world: Rect,
    new_anchor_world: Rect,
    zoom_ratio: f32,
}

impl PortalTransition {
    pub fn new() -> Self {
        let identity = CameraPose {
            pan: Point::new(0.0, 0.0),
            zoom: 1.0,
        };
        let unit = Rect::new(0.0, 0.0, 100.0, 100.0);
        Self {
            phase: PortalTransitionPhase::Idle,
            pacing: PortalPacing::InteractiveExplore,
            elapsed_s: 0.0,
            duration_s: INTERACTIVE_DIVE_DURATION_S,
            launch_velocity: BASE_LAUNCH_VELOCITY,
            reduced_motion: false,
            target_path: None,
            previous_layout: None,
            previous_boundary: None,
            old_cam_start: identity,
            new_cam_end: identity,
            old_anchor_world: unit,
            new_anchor_world: unit,
            zoom_ratio: 1.0,
        }
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
    }

    fn inherited_launch_velocity(&self) -> f32 {
        if self.phase == PortalTransitionPhase::Idle {
            BASE_LAUNCH_VELOCITY
        } else {
            let carried = self.velocity().abs() * 0.35;
            (BASE_LAUNCH_VELOCITY + carried).clamp(BASE_LAUNCH_VELOCITY, SPRING_OMEGA * 0.92)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_dive(
        &mut self,
        target: EntityPath,
        old_boundary: Option<EntityPath>,
        old_layout: ScopeLayout,
        old_cam_start: CameraPose,
        new_cam_end: CameraPose,
        old_anchor_world: Rect,
        new_anchor_world: Rect,
    ) {
        self.start_dive_with_pacing(
            target,
            old_boundary,
            old_layout,
            old_cam_start,
            new_cam_end,
            old_anchor_world,
            new_anchor_world,
            PortalPacing::InteractiveExplore,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_dive_with_pacing(
        &mut self,
        target: EntityPath,
        old_boundary: Option<EntityPath>,
        old_layout: ScopeLayout,
        old_cam_start: CameraPose,
        new_cam_end: CameraPose,
        old_anchor_world: Rect,
        new_anchor_world: Rect,
        pacing: PortalPacing,
    ) {
        self.launch_velocity = self.inherited_launch_velocity();
        self.phase = PortalTransitionPhase::Diving;
        self.pacing = pacing;
        self.elapsed_s = 0.0;
        self.duration_s = if self.reduced_motion {
            REDUCED_MOTION_DURATION_S
        } else {
            match pacing {
                PortalPacing::InteractiveExplore => INTERACTIVE_DIVE_DURATION_S,
                PortalPacing::GuidedFlowStep => GUIDED_DIVE_DURATION_S,
            }
        };
        self.target_path = Some(target);
        self.previous_boundary = old_boundary;
        self.previous_layout = Some(old_layout);
        self.old_cam_start = old_cam_start;
        self.new_cam_end = new_cam_end;
        self.old_anchor_world = old_anchor_world;
        self.new_anchor_world = new_anchor_world;
        self.zoom_ratio = Self::compute_zoom_ratio(
            PortalTransitionPhase::Diving,
            old_cam_start,
            new_cam_end,
            old_anchor_world,
            new_anchor_world,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_ascend(
        &mut self,
        old_boundary: Option<EntityPath>,
        old_layout: ScopeLayout,
        old_cam_start: CameraPose,
        new_cam_end: CameraPose,
        old_anchor_world: Rect,
        new_anchor_world: Rect,
    ) {
        self.start_ascend_with_pacing(
            old_boundary,
            old_layout,
            old_cam_start,
            new_cam_end,
            old_anchor_world,
            new_anchor_world,
            PortalPacing::InteractiveExplore,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_ascend_with_pacing(
        &mut self,
        old_boundary: Option<EntityPath>,
        old_layout: ScopeLayout,
        old_cam_start: CameraPose,
        new_cam_end: CameraPose,
        old_anchor_world: Rect,
        new_anchor_world: Rect,
        pacing: PortalPacing,
    ) {
        self.launch_velocity = self.inherited_launch_velocity();
        self.phase = PortalTransitionPhase::Ascending;
        self.pacing = pacing;
        self.elapsed_s = 0.0;
        self.duration_s = if self.reduced_motion {
            REDUCED_MOTION_DURATION_S
        } else {
            match pacing {
                PortalPacing::InteractiveExplore => INTERACTIVE_ASCEND_DURATION_S,
                PortalPacing::GuidedFlowStep => GUIDED_ASCEND_DURATION_S,
            }
        };
        self.target_path = old_boundary.clone();
        self.previous_boundary = old_boundary;
        self.previous_layout = Some(old_layout);
        self.old_cam_start = old_cam_start;
        self.new_cam_end = new_cam_end;
        self.old_anchor_world = old_anchor_world;
        self.new_anchor_world = new_anchor_world;
        self.zoom_ratio = Self::compute_zoom_ratio(
            PortalTransitionPhase::Ascending,
            old_cam_start,
            new_cam_end,
            old_anchor_world,
            new_anchor_world,
        );
    }

    pub fn update_end_camera(&mut self, new_cam_end: CameraPose) {
        if self.phase == PortalTransitionPhase::Idle {
            return;
        }
        self.new_cam_end = new_cam_end;
        self.zoom_ratio = Self::compute_zoom_ratio(
            self.phase,
            self.old_cam_start,
            self.new_cam_end,
            self.old_anchor_world,
            self.new_anchor_world,
        );
    }

    pub fn cancel(&mut self) {
        self.phase = PortalTransitionPhase::Idle;
        self.elapsed_s = 0.0;
        self.previous_layout = None;
        self.previous_boundary = None;
        self.target_path = None;
    }

    pub fn advance(&mut self, dt_seconds: f64) {
        if self.phase == PortalTransitionPhase::Idle {
            return;
        }
        self.elapsed_s += dt_seconds.max(0.0);
        if self.elapsed_s >= self.duration_s {
            self.cancel();
        }
    }

    pub fn phase(&self) -> PortalTransitionPhase {
        self.phase
    }

    pub fn is_active(&self) -> bool {
        self.phase != PortalTransitionPhase::Idle
    }

    pub fn raw_progress(&self) -> f32 {
        if self.phase == PortalTransitionPhase::Idle {
            return 1.0;
        }
        (self.elapsed_s / self.duration_s.max(1e-4)).clamp(0.0, 1.0) as f32
    }

    pub fn eased_progress(&self) -> f32 {
        if self.phase == PortalTransitionPhase::Idle {
            return 1.0;
        }
        self.eval_transition_curve(self.raw_progress())
    }

    pub fn progress(&self) -> f32 {
        self.eased_progress()
    }

    pub fn velocity(&self) -> f32 {
        if self.phase == PortalTransitionPhase::Idle {
            return 0.0;
        }
        let eps = 0.004f32;
        let t = self.raw_progress();
        let t0 = (t - eps).max(0.0);
        let t1 = (t + eps).min(1.0);
        let dt = (t1 - t0).max(1e-4) * self.duration_s as f32;
        (self.eval_transition_curve(t1) - self.eval_transition_curve(t0)) / dt
    }

    pub fn previous_layout(&self) -> Option<&ScopeLayout> {
        self.previous_layout.as_ref()
    }

    pub fn target_path(&self) -> Option<&EntityPath> {
        self.target_path.as_ref()
    }

    pub fn old_anchor_world(&self) -> Rect {
        self.old_anchor_world
    }

    pub fn new_anchor_world(&self) -> Rect {
        self.new_anchor_world
    }

    pub fn camera_poses(&self) -> (CameraPose, CameraPose) {
        if self.phase == PortalTransitionPhase::Idle {
            return (self.new_cam_end, self.old_cam_start);
        }
        let u = self.eased_progress();
        let old_center = self.old_anchor_world.center();
        let new_center = self.new_anchor_world.center();

        let c0 = Point::new(
            old_center.x * self.old_cam_start.zoom + self.old_cam_start.pan.x,
            old_center.y * self.old_cam_start.zoom + self.old_cam_start.pan.y,
        );
        let c1 = Point::new(
            new_center.x * self.new_cam_end.zoom + self.new_cam_end.pan.x,
            new_center.y * self.new_cam_end.zoom + self.new_cam_end.pan.y,
        );
        let cu = Point::new(c0.x + (c1.x - c0.x) * u, c0.y + (c1.y - c0.y) * u);

        let ratio = if self.reduced_motion {
            1.0
        } else {
            self.zoom_ratio
        };

        let old_zoom = (self.old_cam_start.zoom * ratio.powf(u)).clamp(0.04, 12.0);
        let old_pan = Point::new(
            cu.x - old_center.x * old_zoom,
            cu.y - old_center.y * old_zoom,
        );

        let curr_zoom = (self.new_cam_end.zoom * ratio.powf(u - 1.0)).clamp(0.04, 12.0);
        let curr_pan = Point::new(
            cu.x - new_center.x * curr_zoom,
            cu.y - new_center.y * curr_zoom,
        );

        (
            CameraPose {
                pan: curr_pan,
                zoom: curr_zoom,
            },
            CameraPose {
                pan: old_pan,
                zoom: old_zoom,
            },
        )
    }

    pub fn map_old_point_to_current(&self, pt: Point) -> Point {
        let (curr_cam, old_cam) = self.camera_poses();
        let sx = pt.x * old_cam.zoom + old_cam.pan.x;
        let sy = pt.y * old_cam.zoom + old_cam.pan.y;
        let inv_curr = 1.0 / curr_cam.zoom.max(1e-4);
        Point::new((sx - curr_cam.pan.x) * inv_curr, (sy - curr_cam.pan.y) * inv_curr)
    }

    pub fn map_old_rect_to_current(&self, rect: Rect) -> (Rect, f32) {
        let (curr_cam, old_cam) = self.camera_poses();
        let top_left = self.map_old_point_to_current(Point::new(rect.x, rect.y));
        let scale = old_cam.zoom / curr_cam.zoom.max(1e-4);
        (
            Rect::new(
                top_left.x,
                top_left.y,
                rect.width * scale,
                rect.height * scale,
            ),
            scale,
        )
    }

    pub fn map_old_curve_to_current(&self, curve: CubicBezierCurve) -> CubicBezierCurve {
        CubicBezierCurve {
            p0: self.map_old_point_to_current(curve.p0),
            p1: self.map_old_point_to_current(curve.p1),
            p2: self.map_old_point_to_current(curve.p2),
            p3: self.map_old_point_to_current(curve.p3),
        }
    }

    pub fn interpolate_rect(from: Rect, to: Rect, t: f32) -> Rect {
        let a = t.clamp(0.0, 1.0);
        Rect::new(
            from.x + (to.x - from.x) * a,
            from.y + (to.y - from.y) * a,
            from.width + (to.width - from.width) * a,
            from.height + (to.height - from.height) * a,
        )
    }

    fn eval_transition_curve(&self, raw: f32) -> f32 {
        let t = raw.clamp(0.0, 1.0);
        if self.reduced_motion {
            return 1.0 - (1.0 - t).powi(3);
        }
        match self.pacing {
            PortalPacing::InteractiveExplore => {
                let v0 = self.launch_velocity.min(SPRING_OMEGA);
                let sample = |u: f32| -> f32 {
                    1.0 - (1.0 + (SPRING_OMEGA - v0) * u) * (-SPRING_OMEGA * u).exp()
                };
                let norm = sample(1.0).max(1e-4);
                (sample(t) / norm).clamp(0.0, 1.0)
            }
            PortalPacing::GuidedFlowStep => {
                let smooth = t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
                (0.14 * t + 0.86 * smooth).clamp(0.0, 1.0)
            }
        }
    }

    fn compute_zoom_ratio(
        phase: PortalTransitionPhase,
        old_cam_start: CameraPose,
        new_cam_end: CameraPose,
        old_anchor_world: Rect,
        new_anchor_world: Rect,
    ) -> f32 {
        let w0 = (old_anchor_world.width * old_cam_start.zoom).max(8.0);
        let h0 = (old_anchor_world.height * old_cam_start.zoom).max(8.0);
        let w1 = (new_anchor_world.width * new_cam_end.zoom).max(8.0);
        let h1 = (new_anchor_world.height * new_cam_end.zoom).max(8.0);
        let geom = ((w1 / w0) * (h1 / h0)).sqrt();
        match phase {
            PortalTransitionPhase::Diving => geom.clamp(1.55, 2.35),
            PortalTransitionPhase::Ascending => geom.clamp(0.42, 0.65),
            PortalTransitionPhase::Idle => 1.0,
        }
    }
}

impl Default for PortalTransition {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guided_flow_step_glides_gently_instead_of_snapping_in_first_200ms() {
        let mut portal = PortalTransition::new();
        let cam = CameraPose {
            pan: Point::new(0.0, 0.0),
            zoom: 1.0,
        };
        let rect = Rect::new(0.0, 0.0, 200.0, 120.0);
        let layout = ScopeLayout {
            boundary: None,
            nodes: Default::default(),
            edges: Vec::new(),
            world_bounds: rect,
        };
        portal.start_dive_with_pacing(
            EntityPath::parse("payments").unwrap(),
            None,
            layout,
            cam,
            cam,
            rect,
            rect,
            PortalPacing::GuidedFlowStep,
        );
        portal.advance(0.20);
        let p_200ms = portal.progress();
        assert!(portal.is_active());
        assert!(
            p_200ms > 0.05 && p_200ms < 0.35,
            "expected readable < 35% progress at 200ms, got {p_200ms}"
        );
        portal.advance(0.65);
        assert!(portal.is_active());
        portal.advance(0.15);
        assert!(!portal.is_active());
    }
}
