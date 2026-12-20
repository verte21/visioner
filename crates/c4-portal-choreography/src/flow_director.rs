use std::collections::{BTreeMap, BTreeSet};

use c4_layout::{
    CubicBezierCurve, EmbeddedFontMetrics, Point, Rect, ScopeLayout, layout_scope,
};
use c4_model::{
    AccentTone, C4Entity, C4WorkspaceModel, EntityPath, FlowOperation, FlowStep, InspectGroup,
    SourceLocation, WorkspacePurpose,
};
use rune_motion::Spring;
use serde::{Deserialize, Serialize};

use crate::camera::{CameraPose, CanvasInsets, SpringCamera};
use crate::portal::{PortalPacing, PortalTransition, PortalTransitionPhase};

const ANTICIPATE_DIVE_S: f64 = 0.44;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeVisualPose {
    pub entity: C4Entity,
    pub world_rect: Rect,
    pub canonical_rect: Rect,
    pub opacity: f32,
    pub scale: f32,
    pub font_scale: f32,
    pub is_ghost: bool,
    pub is_external_neighbor: bool,
    pub is_selected: bool,
    pub is_hovered: bool,
    pub is_spotlighted: bool,
    pub is_dimmed: bool,
    pub arrival_pulse: f32,
    pub arrival_flash: f32,
    pub departure_flash: f32,
    pub landing_pulse: f32,
    pub origin_echo_pulse: f32,
    pub target_highlight: f32,
    pub child_count: usize,
    pub runtime_badge: Option<String>,
    pub runtime_accent: Option<AccentTone>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EdgeVisualPose {
    pub from: EntityPath,
    pub to: EntityPath,
    pub label: String,
    pub protocol: Option<String>,
    pub active_payload: Option<String>,
    pub transit_glow: f32,
    pub aggregated_call_count: usize,
    pub curve: CubicBezierCurve,
    pub label_anchor: Point,
    pub opacity: f32,
    pub label_opacity: f32,
    pub highlighted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivePacketPose {
    pub from: EntityPath,
    pub to: EntityPath,
    pub payload: String,
    pub position: Point,
    pub tangent: Point,
    pub progress: f32,
    pub curve: CubicBezierCurve,
    pub curve_t: f32,
    pub trail_start_t: f32,
    pub head_scale: f32,
    pub opacity: f32,
    pub pill_opacity: f32,
    pub launch_flare: f32,
    pub impact_progress: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoundaryVisualPose {
    pub path: EntityPath,
    pub label: String,
    pub world_rect: Rect,
    pub fill_alpha: f32,
    pub border_alpha: f32,
    pub dashed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BreadcrumbSegment {
    pub scope: Option<EntityPath>,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepNarrative {
    pub flow_id: String,
    pub flow_title: String,
    pub step_index: usize,
    pub total_steps: usize,
    pub step_title: String,
    pub explain: Option<String>,
    pub notes: Option<String>,
    #[serde(default)]
    pub source: Option<SourceLocation>,
    pub inspect_groups: Vec<InspectGroup>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowSummary {
    pub index: usize,
    pub id: String,
    pub title: String,
    pub step_count: usize,
    pub touched_entities: Vec<EntityPath>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelationshipSummary {
    pub peer_label: String,
    pub label: String,
    pub protocol: Option<String>,
    pub is_outbound: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderSceneSnapshot {
    pub workspace_title: String,
    pub workspace_purpose: WorkspacePurpose,
    pub workspace_notes: Option<String>,
    pub active_scope: Option<EntityPath>,
    pub breadcrumbs: Vec<BreadcrumbSegment>,
    pub boundary: Option<BoundaryVisualPose>,
    pub nodes: Vec<NodeVisualPose>,
    pub edges: Vec<EdgeVisualPose>,
    pub packets: Vec<ActivePacketPose>,
    pub camera_pan: Point,
    pub camera_zoom: f32,
    pub portal_phase: PortalTransitionPhase,
    pub portal_progress: f32,
    pub portal_focal_world: Option<Point>,
    pub transition_banner: Option<(String, String)>,
    pub transition_banner_alpha: f32,
    pub transition_banner_is_ascend: bool,
    pub scope_arrival_glow: f32,
    pub selected_node: Option<EntityPath>,
    pub selected_relationships: Vec<RelationshipSummary>,
    pub hovered_node: Option<EntityPath>,
    pub flow_active: bool,
    pub available_flows: Vec<FlowSummary>,
    pub narrative: Option<StepNarrative>,
    pub flow_playing: bool,
    pub playback_speed: f32,
    pub flow_loop: bool,
    pub step_remaining_s: f32,
    pub motion_active: bool,
    pub is_animating: bool,
}

#[derive(Debug, Clone)]
pub enum DirectorCommand {
    StartFlow(usize),
    ExitFlow,
    ReplayStep,
    Play,
    Pause,
    TogglePlay,
    StepNext,
    StepPrev,
    JumpToStep(usize),
    CycleSpeed,
    ToggleLoop,
    SwitchFlow(usize),
    CycleFlow,
    DrillInto(EntityPath),
    AscendTo(Option<EntityPath>),
    AscendOne,
    SelectNode(Option<EntityPath>),
    CycleSelection(bool),
    HoverNode(Option<EntityPath>),
    ZoomAround { factor: f32, cursor_screen: Point },
    ZoomImmediateAround { factor: f32, cursor_screen: Point },
    PanBy { dx: f32, dy: f32 },
    FitViewport,
    FocusEntities(Vec<EntityPath>),
    ReloadWorkspace(C4WorkspaceModel),
    ReplaceWorkspace(C4WorkspaceModel),
    SetPurpose(WorkspacePurpose),
    CyclePurpose,
}

struct ScheduledPacket {
    from: EntityPath,
    to: EntityPath,
    payload: String,
    start_s: f64,
    duration_s: f64,
}

struct StepTransitionCue {
    banner_tag: String,
    banner_text: String,
    is_ascend: bool,
    is_scope_change: bool,
    emerged_from: Option<EntityPath>,
    entry_targets: BTreeSet<EntityPath>,
    elapsed_s: f64,
    banner_hold_s: f64,
    beacon_start_s: f64,
    beacon_duration_s: f64,
}

impl StepTransitionCue {
    fn total_duration_s(&self) -> f64 {
        let banner_end = 0.16 + self.banner_hold_s + 0.45;
        let beacon_end = self.beacon_start_s + self.beacon_duration_s.max(0.85);
        banner_end.max(beacon_end)
    }

    fn is_active(&self) -> bool {
        self.elapsed_s < self.total_duration_s()
    }

    fn banner_alpha(&self) -> f32 {
        let fade_in = 0.16;
        let fade_out = 0.45;
        let t = self.elapsed_s;
        if t < 0.0 || t >= fade_in + self.banner_hold_s + fade_out {
            0.0
        } else if t < fade_in {
            ease_out_cubic((t / fade_in) as f32)
        } else if t < fade_in + self.banner_hold_s {
            1.0
        } else {
            let out_u = ((t - fade_in - self.banner_hold_s) / fade_out).clamp(0.0, 1.0) as f32;
            1.0 - ease_out_cubic(out_u)
        }
    }

    fn scope_arrival_glow(&self) -> f32 {
        if !self.is_scope_change {
            return 0.0;
        }
        let peak_t = self.beacon_start_s;
        let span = 1.45;
        if self.elapsed_s < peak_t * 0.5 || self.elapsed_s > peak_t + span {
            0.0
        } else if self.elapsed_s < peak_t {
            ((self.elapsed_s - peak_t * 0.5) / (peak_t * 0.5).max(0.05)).clamp(0.0, 1.0) as f32
        } else {
            let u = ((self.elapsed_s - peak_t) / span).clamp(0.0, 1.0) as f32;
            (1.0 - u).powf(1.8)
        }
    }

    fn landing_pulse_for(&self, path: &EntityPath) -> f32 {
        let matches = self
            .entry_targets
            .iter()
            .any(|t| t.is_same_or_descendant_of(path) || path.is_same_or_descendant_of(t));
        if !matches {
            return 0.0;
        }
        let local = self.elapsed_s - self.beacon_start_s;
        if local < 0.0 || local >= self.beacon_duration_s {
            return 0.0;
        }
        (local / self.beacon_duration_s.max(0.05)).clamp(0.0, 1.0) as f32
    }

    fn origin_echo_for(&self, path: &EntityPath) -> f32 {
        if !self.is_ascend {
            return 0.0;
        }
        let Some(ref origin) = self.emerged_from else {
            return 0.0;
        };
        if !origin.is_same_or_descendant_of(path) {
            return 0.0;
        }
        let echo_dur = 0.85;
        let local = self.elapsed_s - (self.beacon_start_s * 0.85);
        if local < 0.0 || local >= echo_dur {
            return 0.0;
        }
        (local / echo_dur).clamp(0.0, 1.0) as f32
    }
}

#[derive(Debug, Clone)]
struct StepAnticipation {
    elapsed_s: f64,
    duration_s: f64,
    start_cam: CameraPose,
    lean_cam: CameraPose,
    primary_targets: BTreeSet<EntityPath>,
    banner_tag: String,
    banner_text: String,
    post_entry_targets: BTreeSet<EntityPath>,
    post_banner_tag: String,
    post_banner_text: String,
    target_scope: EntityPath,
}

impl StepAnticipation {
    fn progress(&self) -> f32 {
        let t = (self.elapsed_s / self.duration_s.max(1e-4)).clamp(0.0, 1.0) as f32;
        t * t * (3.0 - 2.0 * t)
    }

    fn camera_pose(&self) -> CameraPose {
        let u = self.progress();
        let zoom = self.start_cam.zoom + (self.lean_cam.zoom - self.start_cam.zoom) * u;
        let pan = Point::new(
            self.start_cam.pan.x + (self.lean_cam.pan.x - self.start_cam.pan.x) * u,
            self.start_cam.pan.y + (self.lean_cam.pan.y - self.start_cam.pan.y) * u,
        );
        CameraPose { pan, zoom }
    }

    fn envelope(&self) -> f32 {
        ease_out_cubic((self.elapsed_s / 0.09).clamp(0.0, 1.0) as f32)
    }

    fn target_highlight_for(&self, path: &EntityPath) -> f32 {
        if self
            .primary_targets
            .iter()
            .any(|t| t == path || t.is_same_or_descendant_of(path))
        {
            self.envelope()
        } else {
            0.0
        }
    }

    fn has_highlighted_nodes(&self) -> bool {
        !self.primary_targets.is_empty()
    }
}

pub struct StageDirector {
    workspace: C4WorkspaceModel,
    metrics: EmbeddedFontMetrics,
    viewport: (f32, f32),
    insets: CanvasInsets,
    active_scope: Option<EntityPath>,
    current_layout: ScopeLayout,
    camera: SpringCamera,
    portal: PortalTransition,
    step_anticipation: Option<StepAnticipation>,
    transition_cue: Option<StepTransitionCue>,
    flow_active: bool,
    active_flow_idx: usize,
    active_step_idx: usize,
    flow_playing: bool,
    flow_loop: bool,
    playback_speed: f32,
    step_elapsed_s: f64,
    step_duration_s: f64,
    packet_flight_end_s: f64,
    packet_cycle_start_s: f64,
    scheduled_packets: Vec<ScheduledPacket>,
    active_step_edges: Vec<(EntityPath, EntityPath)>,
    runtime_badges: BTreeMap<EntityPath, String>,
    runtime_accents: BTreeMap<EntityPath, AccentTone>,
    spotlighted: BTreeSet<EntityPath>,
    selected_node: Option<EntityPath>,
    hovered_node: Option<EntityPath>,
    portal_zoom_cooldown_s: f64,
    reduced_motion: bool,
}

impl StageDirector {
    pub fn new(workspace: C4WorkspaceModel, viewport: (f32, f32)) -> Self {
        let metrics = EmbeddedFontMetrics::load();
        let insets = CanvasInsets::default();
        let projected = workspace.project_scope(None);
        let layout = layout_scope(&projected, &metrics);
        let mut camera = SpringCamera::new();
        camera.snap_to_bounds_with_insets(layout.world_bounds, viewport, insets);
        let reduced_motion = std::env::var("VISIONER_REDUCED_MOTION")
            .map(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "on"))
            .unwrap_or(false);
        let mut portal = PortalTransition::new();
        portal.set_reduced_motion(reduced_motion);

        Self {
            workspace,
            metrics,
            viewport,
            insets,
            active_scope: None,
            current_layout: layout,
            camera,
            portal,
            step_anticipation: None,
            transition_cue: None,
            flow_active: false,
            active_flow_idx: 0,
            active_step_idx: 0,
            flow_playing: false,
            flow_loop: false,
            playback_speed: 1.0,
            step_elapsed_s: 0.0,
            step_duration_s: 8.0,
            packet_flight_end_s: 0.0,
            packet_cycle_start_s: 0.18,
            scheduled_packets: Vec::new(),
            active_step_edges: Vec::new(),
            runtime_badges: BTreeMap::new(),
            runtime_accents: BTreeMap::new(),
            spotlighted: BTreeSet::new(),
            selected_node: None,
            hovered_node: None,
            portal_zoom_cooldown_s: 0.0,
            reduced_motion,
        }
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
        self.portal.set_reduced_motion(reduced);
    }

    pub fn reduced_motion(&self) -> bool {
        self.reduced_motion
    }

    pub fn measure_text_width(&self, text: &str, size_px: f32, bold: bool, mono: bool) -> f32 {
        self.metrics.measure_width(text, size_px, bold, mono)
    }

    pub fn nudge_camera_to_keep_selected_above_dock(&mut self, bottom_dock_height: f32) {
        if self.portal.is_active() {
            return;
        }
        let Some(ref selected) = self.selected_node else {
            return;
        };
        let Some(node_layout) = self.current_layout.nodes.get(selected) else {
            return;
        };
        let pose = self.camera.pose();
        let screen_bottom = node_layout.rect.bottom() * pose.zoom + pose.pan.y;
        let safe_bottom = (self.viewport.1 - bottom_dock_height - 16.0).max(96.0);
        if screen_bottom > safe_bottom {
            let upward_shift = screen_bottom - safe_bottom;
            let target_pan = Point::new(pose.pan.x, pose.pan.y - upward_shift);
            if self.reduced_motion {
                self.camera.set_pose(CameraPose {
                    pan: target_pan,
                    zoom: pose.zoom,
                });
            } else {
                self.camera
                    .animate_to(target_pan, pose.zoom, Spring::new(0.22, 0.0));
            }
        }
    }

    pub fn workspace(&self) -> &C4WorkspaceModel {
        &self.workspace
    }

    pub fn active_scope(&self) -> Option<&EntityPath> {
        self.active_scope.as_ref()
    }

    pub fn hovered_node(&self) -> Option<&EntityPath> {
        self.hovered_node.as_ref()
    }

    pub fn current_layout(&self) -> &ScopeLayout {
        &self.current_layout
    }

    pub fn camera_pose(&self) -> CameraPose {
        self.effective_camera_pose()
    }

    pub fn effective_camera_pose(&self) -> CameraPose {
        if let Some(ref ant) = self.step_anticipation {
            ant.camera_pose()
        } else if self.portal.is_active() {
            self.portal.camera_poses().0
        } else {
            self.camera.pose()
        }
    }

    pub fn is_camera_or_portal_active(&self) -> bool {
        self.camera.is_animating() || self.portal.is_active() || self.step_anticipation.is_some()
    }

    pub fn has_active_motion(&self) -> bool {
        self.camera.is_animating()
            || self.portal.is_active()
            || self.step_anticipation.is_some()
            || (self.flow_active && !self.scheduled_packets.is_empty())
            || self.transition_cue.as_ref().is_some_and(|cue| cue.is_active())
    }

    fn cancel_anticipation_preserving_pose(&mut self) {
        if self.step_anticipation.is_some() {
            let cur = self.effective_camera_pose();
            self.step_anticipation = None;
            self.camera.set_pose(cur);
        }
    }

    pub fn screen_to_world(&self, pt: Point) -> Point {
        let p = self.effective_camera_pose();
        Point::new(
            (pt.x - p.pan.x) / p.zoom.max(1e-4),
            (pt.y - p.pan.y) / p.zoom.max(1e-4),
        )
    }

    pub fn portal_velocity(&self) -> f32 {
        self.portal.velocity()
    }

    fn active_framing_bounds(&self) -> Rect {
        let full = self.current_layout.world_bounds;
        if !self.flow_active {
            return full;
        }
        let mut active_nodes: BTreeSet<EntityPath> = BTreeSet::new();
        for target in &self.spotlighted {
            for visible_path in self.current_layout.nodes.keys() {
                if target.is_same_or_descendant_of(visible_path)
                    || visible_path.is_same_or_descendant_of(target)
                {
                    active_nodes.insert(visible_path.clone());
                }
            }
        }
        for (from, to) in &self.active_step_edges {
            for visible_path in self.current_layout.nodes.keys() {
                if from.is_same_or_descendant_of(visible_path)
                    || to.is_same_or_descendant_of(visible_path)
                {
                    active_nodes.insert(visible_path.clone());
                }
            }
        }
        if active_nodes.is_empty() || active_nodes.len() >= self.current_layout.nodes.len() {
            return full;
        }
        let Some(mut step_bounds) = self.compute_bounds_for_set(&active_nodes) else {
            return full;
        };
        for edge in &self.current_layout.edges {
            if active_nodes.contains(&edge.from) && active_nodes.contains(&edge.to) {
                let mid = edge.curve.eval_point(0.5);
                step_bounds = step_bounds.union(&Rect::new(mid.x - 60.0, mid.y - 34.0, 120.0, 68.0));
                step_bounds = step_bounds.union(&Rect::new(
                    edge.label_anchor.x - 84.0,
                    edge.label_anchor.y - 24.0,
                    168.0,
                    48.0,
                ));
            }
        }
        let padded = step_bounds.expand(52.0);
        let min_w = (full.width * 0.64).max(520.0);
        let min_h = (full.height * 0.64).max(340.0);
        let framed_w = padded.width.max(min_w).min(full.width);
        let framed_h = padded.height.max(min_h).min(full.height);
        let center = padded.center();
        let x0 = (center.x - framed_w * 0.5).clamp(full.x, (full.right() - framed_w).max(full.x));
        let y0 = (center.y - framed_h * 0.5).clamp(full.y, (full.bottom() - framed_h).max(full.y));
        Rect::new(x0, y0, framed_w, framed_h)
    }

    pub fn set_viewport(&mut self, width: f32, height: f32) {
        if (self.viewport.0 - width).abs() > 0.5 || (self.viewport.1 - height).abs() > 0.5 {
            self.viewport = (width, height);
            if self.step_anticipation.is_some() {
                return;
            }
            let bounds = self.active_framing_bounds();
            if self.portal.is_active() {
                self.camera
                    .snap_to_bounds_with_insets(bounds, self.viewport, self.insets);
                self.portal.update_end_camera(self.camera.pose());
            } else {
                self.camera.fit_bounds_with_insets(
                    bounds,
                    self.viewport,
                    self.insets,
                    Spring::new(0.28, 0.0),
                );
            }
        }
    }

    pub fn set_insets(&mut self, insets: CanvasInsets) {
        let changed = (self.insets.top - insets.top).abs() > 2.0
            || (self.insets.bottom - insets.bottom).abs() > 2.0
            || (self.insets.left - insets.left).abs() > 2.0
            || (self.insets.right - insets.right).abs() > 2.0;
        if changed {
            self.insets = insets;
            if self.step_anticipation.is_some() {
                return;
            }
            let bounds = self.active_framing_bounds();
            if self.portal.is_active() {
                self.camera
                    .snap_to_bounds_with_insets(bounds, self.viewport, self.insets);
                self.portal.update_end_camera(self.camera.pose());
            } else {
                self.camera.fit_bounds_with_insets(
                    bounds,
                    self.viewport,
                    self.insets,
                    Spring::new(0.28, 0.0),
                );
            }
        }
    }

    pub fn snap_insets(&mut self, insets: CanvasInsets) {
        self.insets = insets;
        let bounds = self.active_framing_bounds();
        self.camera
            .snap_to_bounds_with_insets(bounds, self.viewport, self.insets);
        if self.portal.is_active() {
            self.portal.update_end_camera(self.camera.pose());
        }
    }

    pub fn is_flow_active(&self) -> bool {
        self.flow_active
    }

    fn current_scope_ascend_zoom_threshold(&self) -> f32 {
        let fit = crate::camera::compute_fit_pose(
            self.current_layout.world_bounds,
            self.viewport,
            self.insets,
        );
        (fit.zoom * 0.58).clamp(0.30, 0.52)
    }

    fn should_absorb_zoom_during_active_portal(&self, factor: f32) -> bool {
        if !self.portal.is_active() {
            return false;
        }
        match self.portal.phase() {
            PortalTransitionPhase::Ascending => factor <= 1.08 || self.portal.raw_progress() < 0.55,
            PortalTransitionPhase::Diving => factor >= 0.92 || self.portal.raw_progress() < 0.55,
            PortalTransitionPhase::Idle => false,
        }
    }

    fn resolve_zoom_drill_target(&self, cursor_screen: Point) -> Option<EntityPath> {
        if let Some(target) = self.hit_test_node(cursor_screen)
            && self.workspace.has_children(&target)
        {
            return Some(target);
        }
        if let Some(ref sel) = self.selected_node
            && self.current_layout.nodes.contains_key(sel)
            && self.workspace.has_children(sel)
        {
            return Some(sel.clone());
        }
        None
    }

    pub fn hit_test_node(&self, screen_pt: Point) -> Option<EntityPath> {
        let world_pt = self.screen_to_world(screen_pt);
        for (path, node) in &self.current_layout.nodes {
            if node.rect.contains(world_pt) {
                return Some(path.clone());
            }
        }
        None
    }

    pub fn handle_command(&mut self, cmd: DirectorCommand) {
        match cmd {
            DirectorCommand::StartFlow(idx) => {
                let count = self.workspace.flows().len();
                if count == 0 {
                    return;
                }
                let target_idx = idx.min(count - 1);
                let Some(chosen_idx) = (0..count)
                    .map(|offset| (target_idx + offset) % count)
                    .find(|&i| !self.workspace.flows()[i].steps.is_empty())
                else {
                    return;
                };
                self.flow_active = true;
                self.active_flow_idx = chosen_idx;
                self.active_step_idx = 0;
                self.flow_playing = false;
                self.selected_node = None;
                self.runtime_badges.clear();
                self.runtime_accents.clear();
                self.apply_current_step(true);
            }
            DirectorCommand::ExitFlow => {
                self.cancel_anticipation_preserving_pose();
                self.flow_active = false;
                self.flow_playing = false;
                self.transition_cue = None;
                self.scheduled_packets.clear();
                self.active_step_edges.clear();
                self.spotlighted.clear();
                self.runtime_badges.clear();
                self.runtime_accents.clear();
                self.packet_flight_end_s = 0.0;
                self.camera.fit_bounds_with_insets(
                    self.current_layout.world_bounds,
                    self.viewport,
                    self.insets,
                    Spring::new(0.32, 0.04),
                );
            }
            DirectorCommand::ReplayStep => {
                if self.flow_active {
                    self.apply_current_step(true);
                }
            }
            DirectorCommand::Play => {
                if self.workspace.flows().iter().all(|f| f.steps.is_empty()) {
                    return;
                }
                if !self.flow_active {
                    self.handle_command(DirectorCommand::StartFlow(self.active_flow_idx));
                } else if self.active_step_idx + 1 >= self.current_flow_len()
                    && self.step_elapsed_s >= self.step_duration_s
                {
                    self.active_step_idx = 0;
                    self.apply_current_step(true);
                } else if self.step_elapsed_s >= self.step_duration_s {
                    self.step_elapsed_s = 0.0;
                }
                if self.flow_active {
                    self.flow_playing = true;
                }
            }
            DirectorCommand::Pause => {
                self.flow_playing = false;
            }
            DirectorCommand::TogglePlay => {
                if self.workspace.flows().iter().all(|f| f.steps.is_empty()) {
                    return;
                }
                if !self.flow_active {
                    self.handle_command(DirectorCommand::StartFlow(self.active_flow_idx));
                    if self.flow_active {
                        self.flow_playing = true;
                    }
                } else if self.flow_playing {
                    self.flow_playing = false;
                } else {
                    if self.active_step_idx + 1 >= self.current_flow_len()
                        && self.step_elapsed_s >= self.step_duration_s
                    {
                        self.active_step_idx = 0;
                        self.apply_current_step(true);
                    } else if self.step_elapsed_s >= self.step_duration_s {
                        self.step_elapsed_s = 0.0;
                    }
                    self.flow_playing = true;
                }
            }
            DirectorCommand::StepNext => {
                let total = self.current_flow_len();
                if total > 0 {
                    self.flow_playing = false;
                    if !self.flow_active {
                        self.flow_active = true;
                        self.active_step_idx = 0;
                        self.selected_node = None;
                        self.runtime_badges.clear();
                        self.runtime_accents.clear();
                    } else {
                        self.active_step_idx = (self.active_step_idx + 1) % total;
                    }
                    self.apply_current_step(true);
                }
            }
            DirectorCommand::StepPrev => {
                let total = self.current_flow_len();
                if total > 0 {
                    self.flow_playing = false;
                    if !self.flow_active {
                        self.flow_active = true;
                        self.active_step_idx = total - 1;
                        self.selected_node = None;
                        self.runtime_badges.clear();
                        self.runtime_accents.clear();
                    } else {
                        self.active_step_idx = if self.active_step_idx == 0 {
                            total - 1
                        } else {
                            self.active_step_idx - 1
                        };
                    }
                    self.apply_current_step(true);
                }
            }
            DirectorCommand::JumpToStep(idx) => {
                let total = self.current_flow_len();
                if total > 0 {
                    self.flow_playing = false;
                    if !self.flow_active {
                        self.flow_active = true;
                        self.selected_node = None;
                        self.runtime_badges.clear();
                        self.runtime_accents.clear();
                    }
                    self.active_step_idx = idx.min(total - 1);
                    self.apply_current_step(true);
                }
            }
            DirectorCommand::CycleSpeed => {
                self.playback_speed = if self.playback_speed < 0.8 {
                    1.0
                } else if self.playback_speed < 1.25 {
                    1.5
                } else {
                    0.6
                };
            }
            DirectorCommand::ToggleLoop => {
                self.flow_loop = !self.flow_loop;
            }
            DirectorCommand::SwitchFlow(idx) => {
                if let Some(flow) = self.workspace.flows().get(idx)
                    && !flow.steps.is_empty()
                {
                    self.flow_active = true;
                    self.flow_playing = false;
                    self.active_flow_idx = idx;
                    self.active_step_idx = 0;
                    self.selected_node = None;
                    self.runtime_badges.clear();
                    self.runtime_accents.clear();
                    self.apply_current_step(true);
                }
            }
            DirectorCommand::CycleFlow => {
                let count = self.workspace.flows().len();
                if count == 0 {
                    return;
                }
                if !self.flow_active {
                    self.handle_command(DirectorCommand::StartFlow(0));
                } else if count > 1 {
                    if let Some(next_idx) = (1..=count)
                        .map(|off| (self.active_flow_idx + off) % count)
                        .find(|&i| !self.workspace.flows()[i].steps.is_empty())
                    {
                        self.flow_playing = false;
                        self.active_flow_idx = next_idx;
                        self.active_step_idx = 0;
                        self.selected_node = None;
                        self.runtime_badges.clear();
                        self.runtime_accents.clear();
                        self.apply_current_step(true);
                    }
                }
            }
            DirectorCommand::DrillInto(target) => {
                self.cancel_anticipation_preserving_pose();
                self.flow_playing = false;
                self.drill_into(target);
            }
            DirectorCommand::AscendTo(scope) => {
                self.cancel_anticipation_preserving_pose();
                self.flow_playing = false;
                self.ascend_to(scope);
            }
            DirectorCommand::AscendOne => {
                self.cancel_anticipation_preserving_pose();
                self.flow_playing = false;
                let parent = self.active_scope.as_ref().and_then(|s| s.parent());
                if self.active_scope.is_some() {
                    self.ascend_to(parent);
                }
            }
            DirectorCommand::SelectNode(node) => {
                self.selected_node = node;
            }
            DirectorCommand::CycleSelection(reverse) => {
                let keys: Vec<EntityPath> = self.current_layout.nodes.keys().cloned().collect();
                if keys.is_empty() {
                    self.selected_node = None;
                    return;
                }
                let next_idx = match &self.selected_node {
                    None => 0,
                    Some(curr) => {
                        let pos = keys.iter().position(|k| k == curr).unwrap_or(0);
                        if reverse {
                            if pos == 0 { keys.len() - 1 } else { pos - 1 }
                        } else {
                            (pos + 1) % keys.len()
                        }
                    }
                };
                self.selected_node = Some(keys[next_idx].clone());
            }
            DirectorCommand::HoverNode(node) => {
                self.hovered_node = node;
            }
            DirectorCommand::ZoomAround {
                factor,
                cursor_screen,
            } => {
                self.cancel_anticipation_preserving_pose();
                if self.should_absorb_zoom_during_active_portal(factor) {
                    return;
                }
                let cancelled_portal = self.portal.is_active();
                if cancelled_portal {
                    let cur = self.effective_camera_pose();
                    self.camera.set_pose(cur);
                    self.portal.cancel();
                }
                self.camera
                    .zoom_around_screen_point(factor, cursor_screen, Spring::new(0.18, 0.0));
                if !cancelled_portal && self.portal_zoom_cooldown_s <= 0.0 {
                    if factor > 1.0 && self.camera.target_zoom() > 2.35 {
                        if let Some(target) = self.resolve_zoom_drill_target(cursor_screen) {
                            self.flow_playing = false;
                            self.drill_into(target);
                        }
                    } else if factor < 1.0
                        && self.active_scope.is_some()
                        && self.camera.target_zoom() < self.current_scope_ascend_zoom_threshold()
                    {
                        self.flow_playing = false;
                        let parent = self.active_scope.as_ref().and_then(|s| s.parent());
                        self.ascend_to(parent);
                    }
                }
            }
            DirectorCommand::ZoomImmediateAround {
                factor,
                cursor_screen,
            } => {
                self.cancel_anticipation_preserving_pose();
                if self.should_absorb_zoom_during_active_portal(factor) {
                    return;
                }
                let cancelled_portal = self.portal.is_active();
                if cancelled_portal {
                    let cur = self.effective_camera_pose();
                    self.camera.set_pose(cur);
                    self.portal.cancel();
                }
                self.camera
                    .zoom_immediate_around_screen_point(factor, cursor_screen);
                if !cancelled_portal && self.portal_zoom_cooldown_s <= 0.0 {
                    if factor > 1.0 && self.camera.target_zoom() > 2.35 {
                        if let Some(target) = self.resolve_zoom_drill_target(cursor_screen) {
                            self.flow_playing = false;
                            self.drill_into(target);
                        }
                    } else if factor < 1.0
                        && self.active_scope.is_some()
                        && self.camera.target_zoom() < self.current_scope_ascend_zoom_threshold()
                    {
                        self.flow_playing = false;
                        let parent = self.active_scope.as_ref().and_then(|s| s.parent());
                        self.ascend_to(parent);
                    }
                }
            }
            DirectorCommand::PanBy { dx, dy } => {
                self.cancel_anticipation_preserving_pose();
                if self.portal.is_active() {
                    let cur = self.effective_camera_pose();
                    self.camera.set_pose(cur);
                    self.portal.cancel();
                }
                self.camera.pan_by_screen_delta(dx, dy);
            }
            DirectorCommand::FitViewport => {
                self.cancel_anticipation_preserving_pose();
                if self.portal.is_active() {
                    let cur = self.effective_camera_pose();
                    self.camera.set_pose(cur);
                    self.portal.cancel();
                }
                self.camera.fit_bounds_with_insets(
                    self.current_layout.world_bounds,
                    self.viewport,
                    self.insets,
                    Spring::new(0.36, 0.04),
                );
            }
            DirectorCommand::FocusEntities(targets) => {
                self.cancel_anticipation_preserving_pose();
                if self.portal.is_active() {
                    let cur = self.effective_camera_pose();
                    self.camera.set_pose(cur);
                    self.portal.cancel();
                }
                self.spotlighted = targets.into_iter().collect();
                if let Some(bounds) = self.compute_bounds_for_set(&self.spotlighted) {
                    self.camera.fit_bounds_with_insets(
                        bounds.expand(80.0),
                        self.viewport,
                        self.insets,
                        Spring::new(0.38, 0.04),
                    );
                }
            }
            DirectorCommand::ReloadWorkspace(new_ws) => {
                self.workspace = new_ws;
                self.step_anticipation = None;
                self.portal.cancel();
                self.portal_zoom_cooldown_s = 0.0;
                self.hovered_node = None;
                while let Some(scope) = self.active_scope.clone() {
                    if self.workspace.entity(&scope).is_some() && self.workspace.has_children(&scope)
                    {
                        break;
                    }
                    self.active_scope = scope.parent();
                }
                let projected = self.workspace.project_scope(self.active_scope.as_ref());
                self.current_layout = layout_scope(&projected, &self.metrics);
                if let Some(ref sel) = self.selected_node
                    && !self.current_layout.nodes.contains_key(sel)
                {
                    self.selected_node = None;
                }
                self.camera.fit_bounds_with_insets(
                    self.current_layout.world_bounds,
                    self.viewport,
                    self.insets,
                    Spring::new(0.34, 0.04),
                );
                if self.active_flow_idx >= self.workspace.flows().len() {
                    self.active_flow_idx = 0;
                }
                if self.flow_active && self.current_flow_len() > 0 {
                    self.active_step_idx = self
                        .active_step_idx
                        .min(self.current_flow_len().saturating_sub(1));
                    self.apply_current_step(false);
                } else {
                    self.flow_active = false;
                    self.flow_playing = false;
                    self.scheduled_packets.clear();
                    self.active_step_edges.clear();
                    self.spotlighted.clear();
                    self.runtime_badges.clear();
                    self.runtime_accents.clear();
                }
            }
            DirectorCommand::ReplaceWorkspace(new_ws) => {
                self.workspace = new_ws;
                self.step_anticipation = None;
                self.portal.cancel();
                self.portal_zoom_cooldown_s = 0.0;
                self.transition_cue = None;
                self.active_scope = None;
                self.selected_node = None;
                self.hovered_node = None;
                self.flow_active = false;
                self.flow_playing = false;
                self.active_flow_idx = 0;
                self.active_step_idx = 0;
                self.scheduled_packets.clear();
                self.active_step_edges.clear();
                self.spotlighted.clear();
                self.runtime_badges.clear();
                self.runtime_accents.clear();
                let projected = self.workspace.project_scope(None);
                self.current_layout = layout_scope(&projected, &self.metrics);
                self.camera.snap_to_bounds_with_insets(
                    self.current_layout.world_bounds,
                    self.viewport,
                    self.insets,
                );
            }
            DirectorCommand::SetPurpose(purpose) => {
                self.workspace.purpose = purpose;
            }
            DirectorCommand::CyclePurpose => {
                self.workspace.purpose = self.workspace.purpose.next();
            }
        }
    }

    pub fn advance_clock(&mut self, dt_seconds: f64) -> RenderSceneSnapshot {
        let dt = dt_seconds.clamp(0.0, 0.1);
        self.camera.advance(dt);
        self.portal.advance(dt);
        if !self.portal.is_active() && self.portal_zoom_cooldown_s > 0.0 {
            self.portal_zoom_cooldown_s = (self.portal_zoom_cooldown_s - dt).max(0.0);
        }
        if let Some(ref mut cue) = self.transition_cue {
            cue.elapsed_s += dt;
            if !cue.is_active() {
                self.transition_cue = None;
            }
        }

        let mut committed_overtime: Option<(StepAnticipation, f64)> = None;
        if let Some(ref mut ant) = self.step_anticipation {
            ant.elapsed_s += dt;
            if ant.elapsed_s >= ant.duration_s {
                let overtime = (ant.elapsed_s - ant.duration_s).max(0.0);
                if let Some(done) = self.step_anticipation.take() {
                    committed_overtime = Some((done, overtime));
                }
            }
        }
        if let Some((done, overtime)) = committed_overtime {
            self.commit_step_anticipation(done, overtime);
        }

        if self.flow_active {
            if self.flow_playing {
                self.step_elapsed_s += dt * self.playback_speed as f64;
                if self.step_elapsed_s >= self.step_duration_s {
                    let total = self.current_flow_len();
                    if total > 0 {
                        if self.active_step_idx + 1 < total {
                            self.active_step_idx += 1;
                            self.apply_current_step(true);
                        } else if self.flow_loop {
                            self.active_step_idx = 0;
                            self.apply_current_step(true);
                        } else {
                            self.flow_playing = false;
                        }
                    }
                }
            } else {
                self.step_elapsed_s += dt * self.playback_speed as f64;
                if !self.scheduled_packets.is_empty() {
                    let period = self.packet_cycle_period();
                    if self.step_elapsed_s >= self.packet_cycle_start_s + period {
                        self.step_elapsed_s = self.packet_cycle_start_s
                            + (self.step_elapsed_s - self.packet_cycle_start_s) % period;
                    }
                }
            }
        }

        self.snapshot()
    }

    pub fn snapshot(&self) -> RenderSceneSnapshot {
        let portal_active = self.portal.is_active();
        let phase = self.portal.phase();

        let mut nodes = Vec::new();
        let causal_focus = if self.flow_active {
            self.selected_node.as_ref()
        } else {
            self.selected_node.as_ref().or(self.hovered_node.as_ref())
        }
        .filter(|p| self.current_layout.nodes.contains_key(*p));
        let any_spotlight_visible = !self.spotlighted.is_empty()
            && self.current_layout.nodes.keys().any(|k| {
                self.spotlighted
                    .iter()
                    .any(|t| t.is_same_or_descendant_of(k))
            });
        let mut connected_to_focus: BTreeSet<EntityPath> = BTreeSet::new();
        if let Some(focused) = causal_focus {
            connected_to_focus.insert(focused.clone());
            for edge in &self.current_layout.edges {
                if &edge.from == focused {
                    connected_to_focus.insert(edge.to.clone());
                } else if &edge.to == focused {
                    connected_to_focus.insert(edge.from.clone());
                }
            }
        }

        let packets = self.compute_active_packets();
        let portal_u = self.portal.progress();

        let mut edges: Vec<EdgeVisualPose> = Vec::new();

        if portal_active {
            if let Some(prev) = self.portal.previous_layout() {
                let base_ghost = match phase {
                    PortalTransitionPhase::Diving => {
                        (1.0 - (portal_u / 0.72)).clamp(0.0, 1.0).powf(1.3)
                    }
                    PortalTransitionPhase::Ascending => {
                        (1.0 - (portal_u / 0.56)).clamp(0.0, 1.0).powf(1.35)
                    }
                    PortalTransitionPhase::Idle => 0.0,
                };

                if base_ghost > 0.03 {
                    for old_edge in &prev.edges {
                        let mapped_curve = self.portal.map_old_curve_to_current(old_edge.curve);
                        let mapped_anchor =
                            self.portal.map_old_point_to_current(old_edge.label_anchor);
                        edges.push(EdgeVisualPose {
                            from: old_edge.from.clone(),
                            to: old_edge.to.clone(),
                            label: old_edge.label.clone(),
                            protocol: old_edge.protocol.clone(),
                            active_payload: None,
                            transit_glow: 0.0,
                            aggregated_call_count: old_edge.aggregated_call_count,
                            curve: mapped_curve,
                            label_anchor: mapped_anchor,
                            opacity: base_ghost * 0.82,
                            label_opacity: 0.0,
                            highlighted: false,
                        });
                    }
                }

                for (path, old_node) in &prev.nodes {
                    let is_dive_target = phase == PortalTransitionPhase::Diving
                        && self
                            .portal
                            .target_path()
                            .is_some_and(|t| t.is_same_or_descendant_of(path));
                    let node_alpha = if is_dive_target {
                        (1.0 - (portal_u / 0.44)).clamp(0.0, 1.0).powf(1.4)
                    } else {
                        base_ghost
                    };
                    if node_alpha <= 0.02 {
                        continue;
                    }
                    if let Some(entity) = self.workspace.entity(path) {
                        let (mapped_rect, mut font_scale) =
                            self.portal.map_old_rect_to_current(old_node.rect);
                        let world_rect = if is_dive_target {
                            let target_rect = self
                                .current_layout
                                .boundary
                                .as_ref()
                                .map(|b| b.rect)
                                .unwrap_or_else(|| self.portal.new_anchor_world());
                            let morphed =
                                PortalTransition::interpolate_rect(mapped_rect, target_rect, portal_u);
                            font_scale = morphed.width / old_node.rect.width.max(1.0);
                            morphed
                        } else {
                            mapped_rect
                        };
                        nodes.push(NodeVisualPose {
                            entity: entity.clone(),
                            world_rect,
                            canonical_rect: old_node.rect,
                            opacity: node_alpha,
                            scale: 1.0,
                            font_scale,
                            is_ghost: true,
                            is_external_neighbor: old_node.is_external_neighbor,
                            is_selected: false,
                            is_hovered: false,
                            is_spotlighted: false,
                            is_dimmed: false,
                            arrival_pulse: 0.0,
                            arrival_flash: 0.0,
                            departure_flash: 0.0,
                            landing_pulse: 0.0,
                            origin_echo_pulse: 0.0,
                            target_highlight: 0.0,
                            child_count: self.workspace.child_count(path),
                            runtime_badge: entity.initial_badge.clone(),
                            runtime_accent: entity.accent,
                        });
                    }
                }
            }
        }

        for (path, layout) in &self.current_layout.nodes {
            let Some(entity) = self.workspace.entity(path) else {
                continue;
            };
            let mut opacity = 1.0f32;
            let scale = 1.0f32;
            let mut font_scale = 1.0f32;
            let mut rect = layout.rect;

            if portal_active {
                match phase {
                    PortalTransitionPhase::Diving => {
                        opacity = if layout.is_external_neighbor {
                            ((portal_u - 0.18) / 0.65).clamp(0.0, 1.0)
                        } else {
                            ((portal_u - 0.05) / 0.62).clamp(0.0, 1.0)
                        };
                    }
                    PortalTransitionPhase::Ascending => {
                        if self
                            .portal
                            .target_path()
                            .is_some_and(|t| t.is_same_or_descendant_of(path))
                        {
                            let (mapped_old_anchor, _) = self
                                .portal
                                .map_old_rect_to_current(self.portal.old_anchor_world());
                            rect = PortalTransition::interpolate_rect(
                                mapped_old_anchor,
                                layout.rect,
                                portal_u,
                            );
                            font_scale = rect.width / layout.rect.width.max(1.0);
                            opacity = ((portal_u - 0.18) / 0.58).clamp(0.0, 1.0);
                        } else {
                            opacity = ((portal_u - 0.08) / 0.64).clamp(0.0, 1.0);
                        }
                    }
                    PortalTransitionPhase::Idle => {}
                }
            }

            let is_selected = self.selected_node.as_ref() == Some(path);
            let is_hovered = self.hovered_node.as_ref() == Some(path);
            let target_highlight = self
                .step_anticipation
                .as_ref()
                .map(|a| a.target_highlight_for(path))
                .unwrap_or(0.0);
            let (is_spotlighted, is_dimmed) = if let Some(ref ant) = self.step_anticipation {
                if ant.has_highlighted_nodes() {
                    let spot = target_highlight > 0.05;
                    (spot, !spot)
                } else {
                    (false, false)
                }
            } else {
                let spot = self
                    .spotlighted
                    .iter()
                    .any(|t| t.is_same_or_descendant_of(path));
                let dimmed = if any_spotlight_visible && !spot && causal_focus.is_none() {
                    true
                } else if causal_focus.is_some() && !connected_to_focus.contains(path) {
                    true
                } else {
                    false
                };
                (spot, dimmed)
            };

            if is_dimmed {
                if let Some(ref ant) = self.step_anticipation {
                    opacity *= 1.0 - 0.50 * ant.envelope();
                } else {
                    opacity *= 0.52;
                }
            }

            let mut arrival_pulse = 0.0f32;
            let mut arrival_flash = 0.0f32;
            let mut departure_flash = 0.0f32;
            for pkt in &packets {
                if pkt.to.is_same_or_descendant_of(path)
                    && let Some(impact_u) = pkt.impact_progress
                {
                    let flash = compute_impact_flash_envelope(impact_u);
                    if flash > arrival_flash {
                        arrival_flash = flash;
                    }
                    if impact_u > arrival_pulse {
                        arrival_pulse = impact_u;
                    }
                }
                if pkt.from.is_same_or_descendant_of(path) && pkt.launch_flare > departure_flash {
                    departure_flash = pkt.launch_flare;
                }
            }

            let landing_pulse = self
                .transition_cue
                .as_ref()
                .map(|c| c.landing_pulse_for(path))
                .unwrap_or(0.0);
            let origin_echo_pulse = self
                .transition_cue
                .as_ref()
                .map(|c| c.origin_echo_for(path))
                .unwrap_or(0.0);

            nodes.push(NodeVisualPose {
                entity: entity.clone(),
                world_rect: rect,
                canonical_rect: layout.rect,
                opacity,
                scale,
                font_scale,
                is_ghost: false,
                is_external_neighbor: layout.is_external_neighbor,
                is_selected,
                is_hovered,
                is_spotlighted,
                is_dimmed,
                arrival_pulse,
                arrival_flash,
                departure_flash,
                landing_pulse,
                origin_echo_pulse,
                target_highlight,
                child_count: self.workspace.child_count(path),
                runtime_badge: self
                    .runtime_badges
                    .get(path)
                    .cloned()
                    .or_else(|| entity.initial_badge.clone()),
                runtime_accent: self.runtime_accents.get(path).copied().or(entity.accent),
            });
        }

        let boundary = if portal_active {
            match phase {
                PortalTransitionPhase::Diving => self.current_layout.boundary.as_ref().map(|b| {
                    let (mapped_old, _) = self
                        .portal
                        .map_old_rect_to_current(self.portal.old_anchor_world());
                    let world_rect = PortalTransition::interpolate_rect(mapped_old, b.rect, portal_u);
                    let border_alpha = ((portal_u - 0.04) / 0.44).clamp(0.0, 1.0);
                    let fill_alpha = 0.20 * (1.0 - portal_u) + 0.07;
                    BoundaryVisualPose {
                        path: b.path.clone(),
                        label: b.label.clone(),
                        world_rect,
                        fill_alpha,
                        border_alpha,
                        dashed: true,
                    }
                }),
                PortalTransitionPhase::Ascending => {
                    if let Some(b) = self.current_layout.boundary.as_ref() {
                        let border_alpha = ((portal_u - 0.20) / 0.60).clamp(0.0, 1.0);
                        Some(BoundaryVisualPose {
                            path: b.path.clone(),
                            label: b.label.clone(),
                            world_rect: b.rect,
                            fill_alpha: 0.07 * portal_u,
                            border_alpha,
                            dashed: true,
                        })
                    } else {
                        self.portal
                            .previous_layout()
                            .and_then(|prev| prev.boundary.as_ref())
                            .and_then(|old_b| {
                                let border_alpha = (1.0 - (portal_u / 0.60)).clamp(0.0, 1.0);
                                if border_alpha <= 0.02 {
                                    return None;
                                }
                                let (mapped_old, _) =
                                    self.portal.map_old_rect_to_current(old_b.rect);
                                let world_rect = PortalTransition::interpolate_rect(
                                    mapped_old,
                                    self.portal.new_anchor_world(),
                                    portal_u,
                                );
                                Some(BoundaryVisualPose {
                                    path: old_b.path.clone(),
                                    label: old_b.label.clone(),
                                    world_rect,
                                    fill_alpha: 0.07 * border_alpha,
                                    border_alpha,
                                    dashed: true,
                                })
                            })
                    }
                }
                PortalTransitionPhase::Idle => None,
            }
        } else {
            self.current_layout
                .boundary
                .as_ref()
                .map(|b| BoundaryVisualPose {
                    path: b.path.clone(),
                    label: b.label.clone(),
                    world_rect: b.rect,
                    fill_alpha: 0.07,
                    border_alpha: 1.0,
                    dashed: true,
                })
        };

        let edge_fade_in = if portal_active {
            ((portal_u - 0.14) / 0.68).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let label_fade_in = if portal_active {
            ((portal_u - 0.46) / 0.46).clamp(0.0, 1.0)
        } else {
            1.0
        };

        let scope_switch_anticipation = self.step_anticipation.as_ref();
        let multi_scheduled = self.scheduled_packets.len() > 1;
        for edge in &self.current_layout.edges {
            let live_edge_pkt = packets.iter().find(|p| {
                p.from.is_same_or_descendant_of(&edge.from)
                    && p.to.is_same_or_descendant_of(&edge.to)
            });
            let has_packet = live_edge_pkt.is_some();
            let in_active_step = scope_switch_anticipation.is_none()
                && self.flow_active
                && self.active_step_edges.iter().any(|(from, to)| {
                    from.is_same_or_descendant_of(&edge.from)
                        && to.is_same_or_descendant_of(&edge.to)
                });
            let active_payload = if let Some(pkt) = live_edge_pkt {
                if !pkt.payload.is_empty() {
                    Some(pkt.payload.clone())
                } else {
                    None
                }
            } else if in_active_step {
                self.scheduled_packets
                    .iter()
                    .enumerate()
                    .find(|(_, sp)| {
                        sp.from.is_same_or_descendant_of(&edge.from)
                            && sp.to.is_same_or_descendant_of(&edge.to)
                            && !sp.payload.is_empty()
                    })
                    .map(|(idx, sp)| {
                        if multi_scheduled && !sp.payload.starts_with(|c: char| c.is_ascii_digit())
                        {
                            format!("{}. {}", idx + 1, sp.payload)
                        } else {
                            sp.payload.clone()
                        }
                    })
            } else {
                None
            };
            let transit_glow = packets
                .iter()
                .filter(|p| {
                    p.from.is_same_or_descendant_of(&edge.from)
                        && p.to.is_same_or_descendant_of(&edge.to)
                        && p.impact_progress.is_none()
                })
                .map(|p| {
                    let dist = (p.curve_t - 0.50).abs();
                    (1.0 - (dist / 0.24).clamp(0.0, 1.0)).powi(2) * p.opacity
                })
                .fold(0.0f32, f32::max);

            let (highlighted, base_opacity) = if let Some(ant) = scope_switch_anticipation {
                let touches_target = ant.primary_targets.iter().any(|t| {
                    t == &edge.from
                        || t == &edge.to
                        || t.is_same_or_descendant_of(&edge.from)
                        || t.is_same_or_descendant_of(&edge.to)
                });
                if touches_target {
                    (false, 0.85)
                } else {
                    (false, 1.0 - 0.58 * ant.envelope())
                }
            } else {
                let is_hi = has_packet
                    || in_active_step
                    || causal_focus
                        .map(|f| &edge.from == f || &edge.to == f)
                        .unwrap_or(false);
                let base_op = if causal_focus.is_some() && !is_hi {
                    0.34
                } else if self.flow_active && !self.active_step_edges.is_empty() && !is_hi {
                    0.50
                } else {
                    1.0
                };
                (is_hi, base_op)
            };

            edges.push(EdgeVisualPose {
                from: edge.from.clone(),
                to: edge.to.clone(),
                label: edge.label.clone(),
                protocol: edge.protocol.clone(),
                active_payload,
                transit_glow,
                aggregated_call_count: edge.aggregated_call_count,
                curve: edge.curve,
                label_anchor: edge.label_anchor,
                opacity: base_opacity * edge_fade_in,
                label_opacity: label_fade_in,
                highlighted,
            });
        }

        let available_flows: Vec<FlowSummary> = self
            .workspace
            .flows()
            .iter()
            .enumerate()
            .map(|(index, flow)| {
                let mut touched = BTreeSet::new();
                for step in &flow.steps {
                    for op in &step.operations {
                        match op {
                            FlowOperation::Focus { targets } => {
                                for target in targets {
                                    touched.insert(target.clone());
                                }
                            }
                            FlowOperation::DrillInto { target } => {
                                touched.insert(target.clone());
                            }
                            FlowOperation::SendPacket { from, to, .. } => {
                                touched.insert(from.clone());
                                touched.insert(to.clone());
                            }
                            FlowOperation::MutateNode { target, .. } => {
                                touched.insert(target.clone());
                            }
                            FlowOperation::SetLevel { scope }
                            | FlowOperation::AscendTo { scope } => {
                                if let Some(s) = scope {
                                    touched.insert(s.clone());
                                }
                            }
                        }
                    }
                }
                FlowSummary {
                    index,
                    id: flow.id.clone(),
                    title: flow.title.clone(),
                    step_count: flow.steps.len(),
                    touched_entities: touched.into_iter().collect(),
                }
            })
            .collect();

        let narrative = if self.flow_active {
            self.workspace
                .flows()
                .get(self.active_flow_idx)
                .and_then(|flow| {
                    flow.steps.get(self.active_step_idx).map(|step| StepNarrative {
                        flow_id: flow.id.clone(),
                        flow_title: flow.title.clone(),
                        step_index: self.active_step_idx,
                        total_steps: flow.steps.len(),
                        step_title: step.title.clone(),
                        explain: step.explain.clone(),
                        notes: step.notes.clone(),
                        source: resolve_step_source(&self.workspace, step),
                        inspect_groups: step.inspect_groups.clone(),
                    })
                })
        } else {
            None
        };

        let selected_relationships = self.build_selected_relationships();

        let (
            transition_banner,
            transition_banner_alpha,
            transition_banner_is_ascend,
            scope_arrival_glow,
            cue_motion_active,
        ) = if let Some(ref ant) = self.step_anticipation {
            let alpha = ant.envelope();
            let banner = if alpha > 0.01 {
                Some((ant.banner_tag.clone(), ant.banner_text.clone()))
            } else {
                None
            };
            (banner, alpha, false, 0.0, true)
        } else {
            match self.transition_cue.as_ref() {
                Some(cue) => {
                    let alpha = cue.banner_alpha();
                    let banner = if alpha > 0.01 {
                        Some((cue.banner_tag.clone(), cue.banner_text.clone()))
                    } else {
                        None
                    };
                    (
                        banner,
                        alpha,
                        cue.is_ascend,
                        cue.scope_arrival_glow(),
                        cue.is_active(),
                    )
                }
                None => (None, 0.0, false, 0.0, false),
            }
        };

        let packets_in_flight = self.flow_active && !self.scheduled_packets.is_empty();
        let motion_active = self.camera.is_animating()
            || self.portal.is_active()
            || self.step_anticipation.is_some()
            || packets_in_flight
            || cue_motion_active;
        let is_animating = motion_active || (self.flow_active && self.flow_playing);
        let step_remaining_s = ((self.step_duration_s - self.step_elapsed_s).max(0.0) as f32)
            / self.playback_speed.max(0.25);

        let cam = self.effective_camera_pose();
        RenderSceneSnapshot {
            workspace_title: self.workspace.title.clone(),
            workspace_purpose: self.workspace.purpose,
            workspace_notes: self.workspace.notes.clone(),
            active_scope: self.active_scope.clone(),
            breadcrumbs: self.build_breadcrumbs(),
            boundary,
            nodes,
            edges,
            packets,
            camera_pan: cam.pan,
            camera_zoom: cam.zoom,
            portal_phase: phase,
            portal_progress: if portal_active { portal_u } else { 1.0 },
            portal_focal_world: if portal_active {
                Some(self.portal.new_anchor_world().center())
            } else {
                None
            },
            transition_banner,
            transition_banner_alpha,
            transition_banner_is_ascend,
            scope_arrival_glow,
            selected_node: self.selected_node.clone(),
            selected_relationships,
            hovered_node: self.hovered_node.clone(),
            flow_active: self.flow_active,
            available_flows,
            narrative,
            flow_playing: self.flow_playing,
            playback_speed: self.playback_speed,
            flow_loop: self.flow_loop,
            step_remaining_s,
            motion_active,
            is_animating,
        }
    }

    fn build_selected_relationships(&self) -> Vec<RelationshipSummary> {
        let Some(ref selected) = self.selected_node else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for edge in &self.current_layout.edges {
            if &edge.from == selected {
                let peer_label = self
                    .workspace
                    .entity(&edge.to)
                    .map(|e| e.label.clone())
                    .unwrap_or_else(|| edge.to.leaf_id().to_string());
                out.push(RelationshipSummary {
                    peer_label,
                    label: edge.label.clone(),
                    protocol: edge.protocol.clone(),
                    is_outbound: true,
                });
            } else if &edge.to == selected {
                let peer_label = self
                    .workspace
                    .entity(&edge.from)
                    .map(|e| e.label.clone())
                    .unwrap_or_else(|| edge.from.leaf_id().to_string());
                out.push(RelationshipSummary {
                    peer_label,
                    label: edge.label.clone(),
                    protocol: edge.protocol.clone(),
                    is_outbound: false,
                });
            }
        }
        out
    }

    fn resolve_anchor_rect(layout: &ScopeLayout, target: Option<&EntityPath>) -> Rect {
        let mut cursor = target.cloned();
        while let Some(path) = cursor {
            if let Some(node) = layout.nodes.get(&path) {
                return node.rect;
            }
            cursor = path.parent();
        }
        layout.world_bounds
    }

    fn scope_level_and_label(&self, scope: Option<&EntityPath>) -> (String, String) {
        match scope {
            None => ("C1 Context".to_string(), "System Context".to_string()),
            Some(path) => {
                let depth = path.depth();
                let level_tag = match depth {
                    1 => "C2 Containers",
                    2 => "C3 Components",
                    3 => "C4 Code",
                    _ => "C4 Detail",
                };
                let label = self
                    .workspace
                    .entity(path)
                    .map(|e| e.label.clone())
                    .unwrap_or_else(|| path.leaf_id().to_string());
                (level_tag.to_string(), label)
            }
        }
    }

    fn drill_into(&mut self, target: EntityPath) {
        self.drill_into_with_pacing(target, PortalPacing::InteractiveExplore);
    }

    fn drill_into_with_pacing(&mut self, target: EntityPath, pacing: PortalPacing) {
        if !self.workspace.has_children(&target) {
            self.selected_node = Some(target);
            return;
        }
        if self.active_scope.as_ref() == Some(&target) {
            return;
        }
        let old_cam_start = self.effective_camera_pose();
        let old_scope = self.active_scope.clone();
        let old_layout = self.current_layout.clone();
        let old_anchor_world = Self::resolve_anchor_rect(&old_layout, Some(&target));

        self.active_scope = Some(target.clone());
        self.selected_node = None;
        self.hovered_node = None;
        let projected = self.workspace.project_scope(self.active_scope.as_ref());
        self.current_layout = layout_scope(&projected, &self.metrics);
        self.camera.snap_to_bounds_with_insets(
            self.current_layout.world_bounds,
            self.viewport,
            self.insets,
        );
        let new_cam_end = self.camera.pose();
        let new_anchor_world = self
            .current_layout
            .boundary
            .as_ref()
            .map(|b| b.rect)
            .unwrap_or(self.current_layout.world_bounds);
        self.portal.start_dive_with_pacing(
            target.clone(),
            old_scope,
            old_layout,
            old_cam_start,
            new_cam_end,
            old_anchor_world,
            new_anchor_world,
            pacing,
        );
        self.portal_zoom_cooldown_s = if self.reduced_motion { 0.10 } else { 0.22 };
        if pacing == PortalPacing::InteractiveExplore {
            let (lvl, label) = self.scope_level_and_label(Some(&target));
            self.transition_cue = Some(StepTransitionCue {
                banner_tag: "⤵ Inside".to_string(),
                banner_text: format!("{lvl} · {label}"),
                is_ascend: false,
                is_scope_change: true,
                emerged_from: None,
                entry_targets: BTreeSet::new(),
                elapsed_s: 0.0,
                banner_hold_s: 1.35,
                beacon_start_s: 0.52,
                beacon_duration_s: 0.70,
            });
        }
    }

    fn ascend_to(&mut self, target_scope: Option<EntityPath>) {
        self.ascend_to_with_pacing(target_scope, PortalPacing::InteractiveExplore);
    }

    fn ascend_to_with_pacing(&mut self, target_scope: Option<EntityPath>, pacing: PortalPacing) {
        if self.active_scope == target_scope {
            return;
        }
        let old_cam_start = self.effective_camera_pose();
        let old_scope = self.active_scope.clone();
        let old_layout = self.current_layout.clone();
        let old_anchor_world = old_layout
            .boundary
            .as_ref()
            .map(|b| b.rect)
            .unwrap_or(old_layout.world_bounds);

        self.active_scope = target_scope.clone();
        self.selected_node = None;
        self.hovered_node = None;
        let projected = self.workspace.project_scope(self.active_scope.as_ref());
        self.current_layout = layout_scope(&projected, &self.metrics);
        self.camera.snap_to_bounds_with_insets(
            self.current_layout.world_bounds,
            self.viewport,
            self.insets,
        );
        let new_cam_end = self.camera.pose();
        let new_anchor_world = Self::resolve_anchor_rect(&self.current_layout, old_scope.as_ref());
        self.portal.start_ascend_with_pacing(
            old_scope.clone(),
            old_layout,
            old_cam_start,
            new_cam_end,
            old_anchor_world,
            new_anchor_world,
            pacing,
        );
        self.portal_zoom_cooldown_s = if self.reduced_motion { 0.10 } else { 0.22 };
        if pacing == PortalPacing::InteractiveExplore {
            let (lvl, label) = self.scope_level_and_label(target_scope.as_ref());
            let prev_suffix = old_scope
                .as_ref()
                .and_then(|p| self.workspace.entity(p))
                .map(|e| format!(" (from {})", e.label))
                .unwrap_or_default();
            self.transition_cue = Some(StepTransitionCue {
                banner_tag: "⤴ Ascended".to_string(),
                banner_text: format!("{lvl} · {label}{prev_suffix}"),
                is_ascend: true,
                is_scope_change: true,
                emerged_from: old_scope,
                entry_targets: BTreeSet::new(),
                elapsed_s: 0.0,
                banner_hold_s: 1.35,
                beacon_start_s: 0.50,
                beacon_duration_s: 0.80,
            });
        }
    }

    fn find_visible_in_current(&self, target: &EntityPath) -> Option<EntityPath> {
        let mut cursor = Some(target.clone());
        while let Some(path) = cursor {
            if self.current_layout.nodes.contains_key(&path) {
                return Some(path);
            }
            cursor = path.parent();
        }
        None
    }

    fn commit_step_anticipation(&mut self, done: StepAnticipation, overtime: f64) {
        self.camera.set_pose(done.lean_cam);
        self.drill_into_with_pacing(done.target_scope, PortalPacing::GuidedFlowStep);
        let target_bounds = self.active_framing_bounds();
        let framed = crate::camera::compute_fit_pose(target_bounds, self.viewport, self.insets);
        self.camera.set_pose(framed);
        self.portal.update_end_camera(framed);
        self.portal.advance(overtime);
        self.transition_cue = Some(StepTransitionCue {
            banner_tag: done.post_banner_tag,
            banner_text: done.post_banner_text,
            is_ascend: false,
            is_scope_change: true,
            emerged_from: None,
            entry_targets: done.post_entry_targets,
            elapsed_s: overtime,
            banner_hold_s: 1.45,
            beacon_start_s: 0.52,
            beacon_duration_s: 0.82,
        });
    }

    fn apply_current_step(&mut self, animate_transitions: bool) {
        let Some(flow) = self.workspace.flows().get(self.active_flow_idx).cloned() else {
            return;
        };
        let Some(step) = flow.steps.get(self.active_step_idx).cloned() else {
            return;
        };

        let start_cam = self.effective_camera_pose();
        self.step_anticipation = None;
        if self.portal.is_active() {
            self.portal.cancel();
        }
        self.camera.set_pose(start_cam);

        self.step_elapsed_s = 0.0;
        self.scheduled_packets.clear();
        self.active_step_edges.clear();
        self.spotlighted.clear();
        self.runtime_badges.clear();
        self.runtime_accents.clear();
        for prior_step in &flow.steps[..=self.active_step_idx] {
            for op in &prior_step.operations {
                if let FlowOperation::MutateNode {
                    target,
                    badge,
                    accent,
                } = op
                {
                    if let Some(b) = badge {
                        self.runtime_badges.insert(target.clone(), b.clone());
                    }
                    if let Some(a) = accent {
                        self.runtime_accents.insert(target.clone(), *a);
                    }
                }
            }
        }

        let prev_scope = self.active_scope.clone();
        let mut desired_scope = prev_scope.clone();
        let mut explicit_ascend = false;
        for op in &step.operations {
            match op {
                FlowOperation::SetLevel { scope } => {
                    if &desired_scope != scope {
                        explicit_ascend = scope.is_none()
                            || scope.as_ref().is_some_and(|s| {
                                desired_scope
                                    .as_ref()
                                    .is_some_and(|cur| cur.is_descendant_of(s))
                            });
                        desired_scope = scope.clone();
                    }
                }
                FlowOperation::DrillInto { target } => {
                    if self.workspace.has_children(target)
                        && desired_scope.as_ref() != Some(target)
                    {
                        explicit_ascend = false;
                        desired_scope = Some(target.clone());
                    }
                }
                FlowOperation::AscendTo { scope } => {
                    if &desired_scope != scope {
                        explicit_ascend = true;
                        desired_scope = scope.clone();
                    }
                }
                _ => {}
            }
        }

        let prev_depth = prev_scope.as_ref().map_or(0, |p| p.depth());
        let next_depth = desired_scope.as_ref().map_or(0, |p| p.depth());
        let scope_will_change = desired_scope != prev_scope;
        let entering_lower_level = scope_will_change && !explicit_ascend && next_depth > prev_depth;
        let use_animated = animate_transitions && !self.reduced_motion;
        let base_lead_in = if !use_animated {
            0.22
        } else if entering_lower_level {
            1.24
        } else if scope_will_change {
            0.96
        } else {
            0.42
        };

        self.packet_flight_end_s = 0.0;
        self.packet_cycle_start_s = base_lead_in;
        let mut next_packet_start = base_lead_in;
        let mut last_parallel_group: Option<u32> = None;
        let mut group_start = base_lead_in;

        for op in &step.operations {
            match op {
                FlowOperation::Focus { targets } => {
                    self.spotlighted = targets.iter().cloned().collect();
                }
                FlowOperation::SendPacket {
                    from,
                    to,
                    payload,
                    parallel_group,
                } => {
                    let start_s = match parallel_group {
                        Some(g) if Some(*g) == last_parallel_group => group_start,
                        Some(g) => {
                            last_parallel_group = Some(*g);
                            group_start = next_packet_start;
                            group_start
                        }
                        None => {
                            last_parallel_group = None;
                            next_packet_start
                        }
                    };
                    let duration_s = 1.65;
                    self.active_step_edges.push((from.clone(), to.clone()));
                    self.packet_flight_end_s = self.packet_flight_end_s.max(start_s + duration_s);
                    self.scheduled_packets.push(ScheduledPacket {
                        from: from.clone(),
                        to: to.clone(),
                        payload: payload.clone(),
                        start_s,
                        duration_s,
                    });
                    next_packet_start = next_packet_start.max(start_s + duration_s + 0.35);
                }
                FlowOperation::SetLevel { .. }
                | FlowOperation::DrillInto { .. }
                | FlowOperation::AscendTo { .. }
                | FlowOperation::MutateNode { .. } => {}
            }
        }

        if let Some(first_start) = self
            .scheduled_packets
            .iter()
            .map(|p| p.start_s)
            .reduce(f64::min)
        {
            self.packet_cycle_start_s = first_start;
        }

        let mut words = step.title.split_whitespace().count();
        if let Some(ref ex) = step.explain {
            words += ex.split_whitespace().count();
        }
        for group in &step.inspect_groups {
            words += group.title.split_whitespace().count();
            for (k, v) in &group.entries {
                words += k.split_whitespace().count() + v.split_whitespace().count();
            }
        }
        let reading_hold_s = (words as f64 * 0.22).clamp(4.8, 9.0);
        self.step_duration_s = (self.packet_flight_end_s + reading_hold_s).max(7.5);

        let mut post_entry_targets: BTreeSet<EntityPath> = BTreeSet::new();
        if let Some(first_pkt) = self.scheduled_packets.first() {
            post_entry_targets.insert(first_pkt.from.clone());
            if explicit_ascend || !scope_will_change {
                post_entry_targets.insert(first_pkt.to.clone());
            }
        } else {
            post_entry_targets.extend(self.spotlighted.iter().cloned());
        }

        if !use_animated {
            if scope_will_change {
                self.active_scope = desired_scope;
                self.hovered_node = None;
                let projected = self.workspace.project_scope(self.active_scope.as_ref());
                self.current_layout = layout_scope(&projected, &self.metrics);
            }
            let target_bounds = self.active_framing_bounds();
            self.camera
                .snap_to_bounds_with_insets(target_bounds, self.viewport, self.insets);
            let (lvl, scope_label) = self.scope_level_and_label(self.active_scope.as_ref());
            let (banner_tag, banner_text) = if scope_will_change {
                if explicit_ascend {
                    ("⤴ Ascended".to_string(), format!("{lvl} · {scope_label}"))
                } else {
                    ("⤵ Diving In".to_string(), format!("{lvl} · {scope_label}"))
                }
            } else {
                (
                    format!("◎ Step {}/{}", self.active_step_idx + 1, flow.steps.len()),
                    scope_label,
                )
            };
            self.transition_cue = Some(StepTransitionCue {
                banner_tag,
                banner_text,
                is_ascend: explicit_ascend,
                is_scope_change: scope_will_change,
                emerged_from: if explicit_ascend { prev_scope } else { None },
                entry_targets: post_entry_targets,
                elapsed_s: 0.0,
                banner_hold_s: 1.0,
                beacon_start_s: 0.04,
                beacon_duration_s: 0.65,
            });
            return;
        }

        if entering_lower_level
            && let Some(target_scope) = desired_scope
        {
            let safe_cx = self.insets.left
                + (self.viewport.0 - self.insets.left - self.insets.right).max(80.0) * 0.5;
            let safe_cy = self.insets.top
                + (self.viewport.1 - self.insets.top - self.insets.bottom).max(80.0) * 0.5;
            let visible_card = self.find_visible_in_current(&target_scope).or_else(|| {
                self.scheduled_packets.first().and_then(|p| {
                    self.find_visible_in_current(&p.to)
                        .or_else(|| self.find_visible_in_current(&p.from))
                })
            });
            let mut primary_targets = BTreeSet::new();
            let anchor_center = if let Some(ref vc) = visible_card {
                primary_targets.insert(vc.clone());
                self.current_layout.nodes[vc].rect.center()
            } else {
                self.current_layout.world_bounds.center()
            };
            let lean_zoom = (start_cam.zoom * 1.22).clamp(0.24, 2.85);
            let s0_x = anchor_center.x * start_cam.zoom + start_cam.pan.x;
            let s0_y = anchor_center.y * start_cam.zoom + start_cam.pan.y;
            let desired_sx = s0_x + (safe_cx - s0_x) * 0.56;
            let desired_sy = s0_y + (safe_cy - s0_y) * 0.56;
            let lean_cam = CameraPose {
                pan: Point::new(
                    desired_sx - anchor_center.x * lean_zoom,
                    desired_sy - anchor_center.y * lean_zoom,
                ),
                zoom: lean_zoom,
            };
            let (dest_lvl, dest_label) = self.scope_level_and_label(Some(&target_scope));
            let card_label = visible_card
                .as_ref()
                .and_then(|p| self.workspace.entity(p))
                .map(|e| e.label.clone())
                .unwrap_or_else(|| dest_label.clone());
            let banner_text = if card_label == dest_label {
                format!("{card_label}  →  Entering {dest_lvl}")
            } else {
                format!("{card_label}  →  Entering {dest_lvl} · {dest_label}")
            };
            self.transition_cue = None;
            self.step_anticipation = Some(StepAnticipation {
                elapsed_s: 0.0,
                duration_s: ANTICIPATE_DIVE_S,
                start_cam,
                lean_cam,
                primary_targets,
                banner_tag: "🎯 Next Target".to_string(),
                banner_text,
                post_entry_targets,
                post_banner_tag: "⤵ Diving In".to_string(),
                post_banner_text: format!("{dest_lvl} · {dest_label}"),
                target_scope,
            });
        } else if scope_will_change {
            let is_ascend = match desired_scope.clone() {
                None => {
                    self.ascend_to_with_pacing(None, PortalPacing::GuidedFlowStep);
                    true
                }
                Some(s) if explicit_ascend => {
                    self.ascend_to_with_pacing(Some(s), PortalPacing::GuidedFlowStep);
                    true
                }
                Some(s) => {
                    self.drill_into_with_pacing(s, PortalPacing::GuidedFlowStep);
                    false
                }
            };
            let target_bounds = self.active_framing_bounds();
            let framed = crate::camera::compute_fit_pose(target_bounds, self.viewport, self.insets);
            self.camera.set_pose(framed);
            self.portal.update_end_camera(framed);
            let (lvl, scope_label) = self.scope_level_and_label(self.active_scope.as_ref());
            let (banner_tag, banner_text) = if is_ascend {
                let prev_suffix = prev_scope
                    .as_ref()
                    .and_then(|p| self.workspace.entity(p))
                    .map(|e| format!(" (from {})", e.label))
                    .unwrap_or_default();
                (
                    "⤴ Ascended".to_string(),
                    format!("{lvl} · {scope_label}{prev_suffix}"),
                )
            } else {
                (
                    "⤵ Diving In".to_string(),
                    format!("{lvl} · {scope_label}"),
                )
            };
            self.transition_cue = Some(StepTransitionCue {
                banner_tag,
                banner_text,
                is_ascend,
                is_scope_change: true,
                emerged_from: if is_ascend { prev_scope } else { None },
                entry_targets: post_entry_targets,
                elapsed_s: 0.0,
                banner_hold_s: 1.55,
                beacon_start_s: 0.50,
                beacon_duration_s: 0.84,
            });
        } else {
            let target_bounds = self.active_framing_bounds();
            self.camera.fit_bounds_with_insets(
                target_bounds,
                self.viewport,
                self.insets,
                Spring::new(0.54, 0.0),
            );
            let (_, scope_label) = self.scope_level_and_label(self.active_scope.as_ref());
            let entry_label = self
                .scheduled_packets
                .first()
                .and_then(|p| {
                    let from_name = self.resolve_visible_label(&p.from)?;
                    let to_name = self.resolve_visible_label(&p.to)?;
                    Some(format!("{from_name} → {to_name}"))
                })
                .unwrap_or(scope_label);
            self.transition_cue = Some(StepTransitionCue {
                banner_tag: format!("◎ Step {}/{}", self.active_step_idx + 1, flow.steps.len()),
                banner_text: entry_label,
                is_ascend: false,
                is_scope_change: false,
                emerged_from: None,
                entry_targets: post_entry_targets,
                elapsed_s: 0.0,
                banner_hold_s: 1.15,
                beacon_start_s: 0.06,
                beacon_duration_s: 0.58,
            });
        }
    }

    fn resolve_visible_label(&self, target: &EntityPath) -> Option<String> {
        for visible in self.current_layout.nodes.keys() {
            if target.is_same_or_descendant_of(visible) {
                return self.workspace.entity(visible).map(|e| e.label.clone());
            }
        }
        self.workspace.entity(target).map(|e| e.label.clone())
    }

    fn packet_cycle_period(&self) -> f64 {
        ((self.packet_flight_end_s - self.packet_cycle_start_s).max(1.65)) + 0.65
    }

    fn compute_active_packets(&self) -> Vec<ActivePacketPose> {
        if !self.flow_active
            || self.step_anticipation.is_some()
            || self.scheduled_packets.is_empty()
            || self.step_elapsed_s < self.packet_cycle_start_s
        {
            return Vec::new();
        }
        const ARRIVAL_IMPACT_S: f64 = 0.54;
        const COMET_TRAIL_SPAN: f32 = 0.19;
        let period = self.packet_cycle_period();
        let local_s = (self.step_elapsed_s - self.packet_cycle_start_s) % period;
        let multi = self.scheduled_packets.len() > 1;
        let mut active = Vec::new();
        for (idx, pkt) in self.scheduled_packets.iter().enumerate() {
            let rel_start = (pkt.start_s - self.packet_cycle_start_s).max(0.0);
            if local_s < rel_start || local_s > rel_start + pkt.duration_s + ARRIVAL_IMPACT_S {
                continue;
            }
            let payload = if multi && !pkt.payload.starts_with(|c: char| c.is_ascii_digit()) {
                format!("{}. {}", idx + 1, pkt.payload)
            } else {
                pkt.payload.clone()
            };
            let (
                curve_t,
                trail_start_t,
                head_scale,
                progress,
                opacity,
                pill_opacity,
                launch_flare,
                impact_progress,
            ) = if local_s < rel_start + pkt.duration_s {
                let raw_t = ((local_s - rel_start) / pkt.duration_s).clamp(0.0, 1.0) as f32;
                let eased_t = ease_packet_flight(raw_t);
                let trail_start = (eased_t - COMET_TRAIL_SPAN).max(0.0);
                let fade_in = ease_out_cubic((raw_t / 0.09).clamp(0.0, 1.0));
                let pill_in = ease_out_cubic((raw_t / 0.13).clamp(0.0, 1.0));
                let head_sc = 0.68 + 0.32 * ease_out_cubic((raw_t / 0.11).clamp(0.0, 1.0));
                let launch = if raw_t < 0.16 {
                    let lu = raw_t / 0.16;
                    (1.0 - lu).powi(2) * (lu / 0.18).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                (
                    eased_t,
                    trail_start,
                    head_sc,
                    eased_t,
                    fade_in,
                    pill_in,
                    launch,
                    None,
                )
            } else {
                let hold_t = ((local_s - (rel_start + pkt.duration_s)) / ARRIVAL_IMPACT_S)
                    .clamp(0.0, 1.0) as f32;
                let drain_u = ease_out_cubic((hold_t / 0.34).clamp(0.0, 1.0));
                let trail_start = (1.0 - COMET_TRAIL_SPAN) + COMET_TRAIL_SPAN * drain_u;
                let head_sc = 1.0 - 0.76 * ease_out_cubic((hold_t / 0.28).clamp(0.0, 1.0));
                let dot_alpha = (1.0 - (hold_t / 0.38).clamp(0.0, 1.0)).powf(1.4);
                let pill_alpha = (1.0 - (hold_t / 0.48).clamp(0.0, 1.0)).powf(1.55);
                (
                    1.0,
                    trail_start.clamp(0.0, 1.0),
                    head_sc,
                    1.0,
                    dot_alpha,
                    pill_alpha,
                    0.0,
                    Some(hold_t),
                )
            };
            if let Some(curve) = self.resolve_packet_curve(&pkt.from, &pkt.to) {
                active.push(ActivePacketPose {
                    from: pkt.from.clone(),
                    to: pkt.to.clone(),
                    payload,
                    position: curve.eval_point(curve_t),
                    tangent: curve.eval_tangent(curve_t),
                    progress,
                    curve,
                    curve_t,
                    trail_start_t,
                    head_scale,
                    opacity,
                    pill_opacity,
                    launch_flare,
                    impact_progress,
                });
            }
        }
        active
    }

    fn resolve_packet_curve(&self, from: &EntityPath, to: &EntityPath) -> Option<CubicBezierCurve> {
        if let Some(edge) = self
            .current_layout
            .edges
            .iter()
            .find(|e| e.from == *from && e.to == *to)
        {
            return Some(edge.curve);
        }
        if let Some(projected_edge) = self.current_layout.edges.iter().find(|e| {
            from.is_same_or_descendant_of(&e.from) && to.is_same_or_descendant_of(&e.to)
        }) {
            return Some(projected_edge.curve);
        }
        let src_node = self
            .current_layout
            .nodes
            .iter()
            .find(|(k, _)| from.is_same_or_descendant_of(k))
            .map(|(_, n)| n)?;
        let dst_node = self
            .current_layout
            .nodes
            .iter()
            .find(|(k, _)| to.is_same_or_descendant_of(k))
            .map(|(_, n)| n)?;
        let p0 = src_node.rect.center();
        let p3 = dst_node.rect.center();
        let mid_x = (p0.x + p3.x) * 0.5;
        Some(CubicBezierCurve {
            p0,
            p1: Point::new(mid_x, p0.y),
            p2: Point::new(mid_x, p3.y),
            p3,
        })
    }

    fn build_breadcrumbs(&self) -> Vec<BreadcrumbSegment> {
        let mut crumbs = vec![BreadcrumbSegment {
            scope: None,
            label: "Context".to_string(),
        }];
        if let Some(ref scope) = self.active_scope {
            for ancestor in scope.ancestors() {
                let label = self
                    .workspace
                    .entity(&ancestor)
                    .map(|e| e.label.clone())
                    .unwrap_or_else(|| ancestor.leaf_id().to_string());
                crumbs.push(BreadcrumbSegment {
                    scope: Some(ancestor),
                    label,
                });
            }
            let label = self
                .workspace
                .entity(scope)
                .map(|e| e.label.clone())
                .unwrap_or_else(|| scope.leaf_id().to_string());
            crumbs.push(BreadcrumbSegment {
                scope: Some(scope.clone()),
                label,
            });
        }
        crumbs
    }

    fn compute_bounds_for_set(&self, set: &BTreeSet<EntityPath>) -> Option<Rect> {
        self.current_layout
            .nodes
            .iter()
            .filter(|(k, _)| set.iter().any(|t| t.is_same_or_descendant_of(k)))
            .map(|(_, n)| n.rect)
            .reduce(|a, b| a.union(&b))
    }

    fn current_flow_len(&self) -> usize {
        self.workspace
            .flows()
            .get(self.active_flow_idx)
            .map(|f| f.steps.len())
            .unwrap_or(0)
    }
}

fn ease_packet_flight(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0);
    u * u * (1.85 - 0.85 * u)
}

fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

fn compute_impact_flash_envelope(impact_u: f32) -> f32 {
    let u = impact_u.clamp(0.0, 1.0);
    let attack = (u / 0.045).clamp(0.0, 1.0);
    let decay = (1.0 - u).powf(2.5);
    attack * decay
}

fn resolve_entity_or_family_source(
    workspace: &C4WorkspaceModel,
    path: &EntityPath,
) -> Option<SourceLocation> {
    if let Some(src) = workspace.entity(path).and_then(|e| e.source.clone()) {
        return Some(src);
    }
    if let Some(src) = workspace
        .entities()
        .filter(|e| e.path.is_descendant_of(path))
        .find_map(|e| e.source.clone())
    {
        return Some(src);
    }
    path.ancestors()
        .into_iter()
        .rev()
        .find_map(|anc| workspace.entity(&anc).and_then(|e| e.source.clone()))
}

fn resolve_step_source(workspace: &C4WorkspaceModel, step: &FlowStep) -> Option<SourceLocation> {
    if let Some(ref explicit) = step.source {
        return Some(explicit.clone());
    }
    let mut candidates = Vec::new();
    for op in &step.operations {
        if let FlowOperation::MutateNode { target, .. } = op {
            candidates.push(target.clone());
        }
    }
    for op in &step.operations {
        if let FlowOperation::SendPacket { to, from, .. } = op {
            candidates.push(to.clone());
            candidates.push(from.clone());
        }
    }
    for op in &step.operations {
        if let FlowOperation::DrillInto { target } = op {
            candidates.push(target.clone());
        }
    }
    for op in &step.operations {
        if let FlowOperation::Focus { targets } = op {
            candidates.extend(targets.iter().cloned());
        }
    }
    candidates
        .into_iter()
        .find_map(|cand| resolve_entity_or_family_source(workspace, &cand))
}
