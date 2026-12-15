use std::collections::{BTreeMap, BTreeSet};

use c4_layout::{
    CubicBezierCurve, EmbeddedFontMetrics, Point, Rect, ScopeLayout, layout_scope,
};
use c4_model::{
    AccentTone, C4Entity, C4WorkspaceModel, EntityPath, FlowOperation, InspectGroup,
};
use rune_motion::Spring;
use serde::{Deserialize, Serialize};

use crate::camera::{CameraPose, SpringCamera};
use crate::portal::{PortalTransition, PortalTransitionPhase};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeVisualPose {
    pub entity: C4Entity,
    pub world_rect: Rect,
    pub opacity: f32,
    pub scale: f32,
    pub is_external_neighbor: bool,
    pub is_selected: bool,
    pub is_hovered: bool,
    pub is_spotlighted: bool,
    pub is_dimmed: bool,
    pub arrival_pulse: f32,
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
    pub aggregated_call_count: usize,
    pub curve: CubicBezierCurve,
    pub label_anchor: Point,
    pub opacity: f32,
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
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoundaryVisualPose {
    pub path: EntityPath,
    pub label: String,
    pub world_rect: Rect,
    pub fill_alpha: f32,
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
    pub inspect_groups: Vec<InspectGroup>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderSceneSnapshot {
    pub workspace_title: String,
    pub active_scope: Option<EntityPath>,
    pub breadcrumbs: Vec<BreadcrumbSegment>,
    pub boundary: Option<BoundaryVisualPose>,
    pub nodes: Vec<NodeVisualPose>,
    pub edges: Vec<EdgeVisualPose>,
    pub packets: Vec<ActivePacketPose>,
    pub camera_pan: Point,
    pub camera_zoom: f32,
    pub portal_phase: PortalTransitionPhase,
    pub selected_node: Option<EntityPath>,
    pub hovered_node: Option<EntityPath>,
    pub narrative: Option<StepNarrative>,
    pub flow_playing: bool,
    pub playback_speed: f32,
    pub flow_loop: bool,
    pub is_animating: bool,
}

#[derive(Debug, Clone)]
pub enum DirectorCommand {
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
    PanBy { dx: f32, dy: f32 },
    FitViewport,
    FocusEntities(Vec<EntityPath>),
    ReloadWorkspace(C4WorkspaceModel),
}

struct ScheduledPacket {
    from: EntityPath,
    to: EntityPath,
    payload: String,
    start_s: f64,
    duration_s: f64,
}

pub struct StageDirector {
    workspace: C4WorkspaceModel,
    metrics: EmbeddedFontMetrics,
    viewport: (f32, f32),
    active_scope: Option<EntityPath>,
    current_layout: ScopeLayout,
    camera: SpringCamera,
    portal: PortalTransition,
    active_flow_idx: usize,
    active_step_idx: usize,
    flow_playing: bool,
    flow_loop: bool,
    playback_speed: f32,
    step_elapsed_s: f64,
    step_duration_s: f64,
    scheduled_packets: Vec<ScheduledPacket>,
    runtime_badges: BTreeMap<EntityPath, String>,
    runtime_accents: BTreeMap<EntityPath, AccentTone>,
    spotlighted: BTreeSet<EntityPath>,
    selected_node: Option<EntityPath>,
    hovered_node: Option<EntityPath>,
}

impl StageDirector {
    pub fn new(workspace: C4WorkspaceModel, viewport: (f32, f32)) -> Self {
        let metrics = EmbeddedFontMetrics::load();
        let projected = workspace.project_scope(None);
        let layout = layout_scope(&projected, &metrics);
        let mut camera = SpringCamera::new();
        camera.snap_to_bounds(layout.world_bounds, viewport);

        let mut director = Self {
            workspace,
            metrics,
            viewport,
            active_scope: None,
            current_layout: layout,
            camera,
            portal: PortalTransition::new(),
            active_flow_idx: 0,
            active_step_idx: 0,
            flow_playing: false,
            flow_loop: true,
            playback_speed: 1.0,
            step_elapsed_s: 0.0,
            step_duration_s: 2.2,
            scheduled_packets: Vec::new(),
            runtime_badges: BTreeMap::new(),
            runtime_accents: BTreeMap::new(),
            spotlighted: BTreeSet::new(),
            selected_node: None,
            hovered_node: None,
        };
        if !director.workspace.flows().is_empty() {
            director.apply_current_step(false);
        }
        director
    }

    pub fn workspace(&self) -> &C4WorkspaceModel {
        &self.workspace
    }

    pub fn active_scope(&self) -> Option<&EntityPath> {
        self.active_scope.as_ref()
    }

    pub fn current_layout(&self) -> &ScopeLayout {
        &self.current_layout
    }

    pub fn camera_pose(&self) -> CameraPose {
        self.camera.pose()
    }

    pub fn screen_to_world(&self, pt: Point) -> Point {
        self.camera.screen_to_world(pt)
    }

    pub fn portal_velocity(&self) -> f32 {
        self.portal.velocity()
    }

    pub fn set_viewport(&mut self, width: f32, height: f32) {
        if (self.viewport.0 - width).abs() > 0.5 || (self.viewport.1 - height).abs() > 0.5 {
            self.viewport = (width, height);
            self.camera
                .fit_bounds(self.current_layout.world_bounds, self.viewport, Spring::new(0.28, 0.0));
        }
    }

    pub fn hit_test_node(&self, screen_pt: Point) -> Option<EntityPath> {
        let world_pt = self.camera.screen_to_world(screen_pt);
        for (path, node) in &self.current_layout.nodes {
            if node.rect.contains(world_pt) {
                return Some(path.clone());
            }
        }
        None
    }

    pub fn handle_command(&mut self, cmd: DirectorCommand) {
        match cmd {
            DirectorCommand::Play => {
                self.flow_playing = true;
            }
            DirectorCommand::Pause => {
                self.flow_playing = false;
            }
            DirectorCommand::TogglePlay => {
                self.flow_playing = !self.flow_playing;
            }
            DirectorCommand::StepNext => {
                let total = self.current_flow_len();
                if total > 0 {
                    self.active_step_idx = (self.active_step_idx + 1) % total;
                    self.apply_current_step(true);
                }
            }
            DirectorCommand::StepPrev => {
                let total = self.current_flow_len();
                if total > 0 {
                    self.active_step_idx = if self.active_step_idx == 0 {
                        total - 1
                    } else {
                        self.active_step_idx - 1
                    };
                    self.apply_current_step(true);
                }
            }
            DirectorCommand::JumpToStep(idx) => {
                let total = self.current_flow_len();
                if total > 0 {
                    self.active_step_idx = idx.min(total - 1);
                    self.apply_current_step(true);
                }
            }
            DirectorCommand::CycleSpeed => {
                self.playback_speed = if self.playback_speed < 0.75 {
                    1.0
                } else if self.playback_speed < 1.35 {
                    1.75
                } else {
                    0.5
                };
            }
            DirectorCommand::ToggleLoop => {
                self.flow_loop = !self.flow_loop;
            }
            DirectorCommand::SwitchFlow(idx) => {
                if idx < self.workspace.flows().len() {
                    self.active_flow_idx = idx;
                    self.active_step_idx = 0;
                    self.apply_current_step(true);
                }
            }
            DirectorCommand::CycleFlow => {
                let count = self.workspace.flows().len();
                if count > 1 {
                    self.active_flow_idx = (self.active_flow_idx + 1) % count;
                    self.active_step_idx = 0;
                    self.apply_current_step(true);
                }
            }
            DirectorCommand::DrillInto(target) => {
                self.drill_into(target);
            }
            DirectorCommand::AscendTo(scope) => {
                self.ascend_to(scope);
            }
            DirectorCommand::AscendOne => {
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
                self.camera
                    .zoom_around_screen_point(factor, cursor_screen, Spring::new(0.24, 0.0));
                if factor > 1.0 && self.camera.target_zoom() > 2.35 {
                    if let Some(target) = self.hit_test_node(cursor_screen) {
                        if self.workspace.has_children(&target) {
                            self.drill_into(target);
                        }
                    }
                } else if factor < 1.0 && self.camera.target_zoom() < 0.48 && self.active_scope.is_some() {
                    let parent = self.active_scope.as_ref().and_then(|s| s.parent());
                    self.ascend_to(parent);
                }
            }
            DirectorCommand::PanBy { dx, dy } => {
                self.camera.pan_by_screen_delta(dx, dy);
            }
            DirectorCommand::FitViewport => {
                self.camera
                    .fit_bounds(self.current_layout.world_bounds, self.viewport, Spring::new(0.36, 0.04));
            }
            DirectorCommand::FocusEntities(targets) => {
                self.spotlighted = targets.into_iter().collect();
                if let Some(bounds) = self.compute_bounds_for_set(&self.spotlighted) {
                    self.camera
                        .fit_bounds(bounds.expand(80.0), self.viewport, Spring::new(0.38, 0.04));
                }
            }
            DirectorCommand::ReloadWorkspace(new_ws) => {
                self.workspace = new_ws;
                if let Some(ref scope) = self.active_scope {
                    if self.workspace.entity(scope).is_none() {
                        self.active_scope = None;
                    }
                }
                let projected = self.workspace.project_scope(self.active_scope.as_ref());
                self.current_layout = layout_scope(&projected, &self.metrics);
                self.camera
                    .fit_bounds(self.current_layout.world_bounds, self.viewport, Spring::new(0.34, 0.04));
                if self.active_flow_idx >= self.workspace.flows().len() {
                    self.active_flow_idx = 0;
                }
                if !self.workspace.flows().is_empty() {
                    self.active_step_idx = self
                        .active_step_idx
                        .min(self.current_flow_len().saturating_sub(1));
                    self.apply_current_step(false);
                } else {
                    self.scheduled_packets.clear();
                }
            }
        }
    }

    pub fn advance_clock(&mut self, dt_seconds: f64) -> RenderSceneSnapshot {
        let dt = dt_seconds.clamp(0.0, 0.1);
        self.camera.advance(dt);
        self.portal.advance(dt);

        if !self.scheduled_packets.is_empty() || self.flow_playing {
            self.step_elapsed_s += dt * self.playback_speed as f64;
            if self.flow_playing && self.step_elapsed_s >= self.step_duration_s {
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
        }

        self.snapshot()
    }

    pub fn snapshot(&self) -> RenderSceneSnapshot {
        let portal_active = self.portal.is_active();
        let phase = self.portal.phase();

        let mut nodes = Vec::new();
        let causal_focus = self.selected_node.as_ref().or(self.hovered_node.as_ref());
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

        for (path, layout) in &self.current_layout.nodes {
            let Some(entity) = self.workspace.entity(path) else {
                continue;
            };
            let (mut opacity, mut scale) = if portal_active && !layout.is_external_neighbor {
                self.portal.child_reveal_for_rank(layout.rank)
            } else {
                (1.0, 1.0)
            };

            let mut rect = layout.rect;
            if portal_active && layout.is_external_neighbor {
                if let Some(prev) = self.portal.previous_layout() {
                    if let Some(prev_node) = prev.nodes.get(path) {
                        rect = PortalTransition::interpolate_rect(
                            prev_node.rect,
                            layout.rect,
                            self.portal.progress(),
                        );
                    }
                }
            }

            let is_selected = self.selected_node.as_ref() == Some(path);
            let is_hovered = self.hovered_node.as_ref() == Some(path);
            let is_spotlighted = self.spotlighted.contains(path);
            let is_dimmed = if !self.spotlighted.is_empty() && !is_spotlighted && causal_focus.is_none() {
                true
            } else if causal_focus.is_some() && !connected_to_focus.contains(path) {
                true
            } else {
                false
            };

            if is_dimmed {
                opacity *= 0.42;
            }
            if is_hovered && !is_selected {
                scale *= 1.02;
            }

            let arrival_pulse = packets
                .iter()
                .filter(|pkt| &pkt.to == path && pkt.progress >= 0.85)
                .map(|pkt| ((pkt.progress - 0.85) / 0.15).clamp(0.0, 1.0))
                .fold(0.0f32, f32::max);

            nodes.push(NodeVisualPose {
                entity: entity.clone(),
                world_rect: rect,
                opacity,
                scale,
                is_external_neighbor: layout.is_external_neighbor,
                is_selected,
                is_hovered,
                is_spotlighted,
                is_dimmed,
                arrival_pulse,
                child_count: self.workspace.child_count(path),
                runtime_badge: self
                    .runtime_badges
                    .get(path)
                    .cloned()
                    .or_else(|| entity.initial_badge.clone()),
                runtime_accent: self.runtime_accents.get(path).copied().or(entity.accent),
            });
        }

        if portal_active {
            let old_opacity = self.portal.old_sibling_opacity();
            if old_opacity > 0.02 {
                if let Some(prev) = self.portal.previous_layout() {
                    for (path, old_node) in &prev.nodes {
                        if self.current_layout.nodes.contains_key(path) {
                            continue;
                        }
                        if self.portal.target_path() == Some(path) {
                            continue;
                        }
                        if let Some(entity) = self.workspace.entity(path) {
                            nodes.push(NodeVisualPose {
                                entity: entity.clone(),
                                world_rect: old_node.rect,
                                opacity: old_opacity,
                                scale: 0.96,
                                is_external_neighbor: old_node.is_external_neighbor,
                                is_selected: false,
                                is_hovered: false,
                                is_spotlighted: false,
                                is_dimmed: true,
                                arrival_pulse: 0.0,
                                child_count: self.workspace.child_count(path),
                                runtime_badge: entity.initial_badge.clone(),
                                runtime_accent: entity.accent,
                            });
                        }
                    }
                }
            }
        }

        let boundary = self.current_layout.boundary.as_ref().map(|b| {
            let mut world_rect = b.rect;
            let mut fill_alpha = 0.07f32;
            if portal_active {
                let morph_t = self.portal.boundary_morph_t();
                if let Some(prev) = self.portal.previous_layout() {
                    if let Some(prev_card) = prev.nodes.get(&b.path) {
                        world_rect = PortalTransition::interpolate_rect(
                            prev_card.rect,
                            b.rect,
                            morph_t,
                        );
                        fill_alpha = 0.95 - 0.88 * morph_t;
                    }
                }
            }
            BoundaryVisualPose {
                path: b.path.clone(),
                label: b.label.clone(),
                world_rect,
                fill_alpha,
                dashed: true,
            }
        });

        let edges: Vec<EdgeVisualPose> = self
            .current_layout
            .edges
            .iter()
            .map(|edge| {
                let mut curve = edge.curve;
                if portal_active {
                    let morph_t = self.portal.boundary_morph_t();
                    if let Some(prev) = self.portal.previous_layout() {
                        if let Some(prev_edge) = prev.edges.iter().find(|pe| {
                            (pe.from == edge.from || edge.from.is_descendant_of(&pe.from))
                                && (pe.to == edge.to || edge.to.is_descendant_of(&pe.to))
                        }) {
                            curve = prev_edge.curve.lerp(&edge.curve, morph_t);
                        }
                    }
                }

                let has_packet = packets
                    .iter()
                    .any(|p| p.from == edge.from && p.to == edge.to);
                let highlighted = has_packet
                    || causal_focus
                        .map(|f| &edge.from == f || &edge.to == f)
                        .unwrap_or(false);
                let opacity = if causal_focus.is_some() && !highlighted {
                    0.22
                } else if portal_active {
                    0.35 + 0.65 * self.portal.progress()
                } else {
                    1.0
                };

                EdgeVisualPose {
                    from: edge.from.clone(),
                    to: edge.to.clone(),
                    label: edge.label.clone(),
                    protocol: edge.protocol.clone(),
                    aggregated_call_count: edge.aggregated_call_count,
                    curve,
                    label_anchor: curve.eval_point(0.5),
                    opacity,
                    highlighted,
                }
            })
            .collect();

        let narrative = self
            .workspace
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
                    inspect_groups: step.inspect_groups.clone(),
                })
            });

        let packets_active = self.scheduled_packets.iter().any(|pkt| {
            self.step_elapsed_s < pkt.start_s + pkt.duration_s + 0.08
        });
        let is_animating =
            self.camera.is_animating() || self.portal.is_active() || packets_active || self.flow_playing;

        let cam = self.camera.pose();
        RenderSceneSnapshot {
            workspace_title: self.workspace.title.clone(),
            active_scope: self.active_scope.clone(),
            breadcrumbs: self.build_breadcrumbs(),
            boundary,
            nodes,
            edges,
            packets,
            camera_pan: cam.pan,
            camera_zoom: cam.zoom,
            portal_phase: phase,
            selected_node: self.selected_node.clone(),
            hovered_node: self.hovered_node.clone(),
            narrative,
            flow_playing: self.flow_playing,
            playback_speed: self.playback_speed,
            flow_loop: self.flow_loop,
            is_animating,
        }
    }

    fn drill_into(&mut self, target: EntityPath) {
        if !self.workspace.has_children(&target) {
            self.selected_node = Some(target);
            return;
        }
        if self.active_scope.as_ref() == Some(&target) {
            return;
        }
        let old_scope = self.active_scope.clone();
        let old_layout = self.current_layout.clone();
        self.active_scope = Some(target.clone());
        let projected = self.workspace.project_scope(self.active_scope.as_ref());
        self.current_layout = layout_scope(&projected, &self.metrics);
        self.portal.start_dive(target, old_scope, old_layout);
        self.camera.fit_bounds(
            self.current_layout.world_bounds,
            self.viewport,
            Spring::new(0.42, 0.05),
        );
    }

    fn ascend_to(&mut self, target_scope: Option<EntityPath>) {
        if self.active_scope == target_scope {
            return;
        }
        let old_scope = self.active_scope.clone();
        let old_layout = self.current_layout.clone();
        self.active_scope = target_scope;
        let projected = self.workspace.project_scope(self.active_scope.as_ref());
        self.current_layout = layout_scope(&projected, &self.metrics);
        self.portal.start_ascend(old_scope, old_layout);
        self.camera.fit_bounds(
            self.current_layout.world_bounds,
            self.viewport,
            Spring::new(0.42, 0.05),
        );
    }

    fn apply_current_step(&mut self, animate_transitions: bool) {
        let Some(flow) = self.workspace.flows().get(self.active_flow_idx).cloned() else {
            return;
        };
        let Some(step) = flow.steps.get(self.active_step_idx).cloned() else {
            return;
        };

        self.step_elapsed_s = 0.0;
        self.scheduled_packets.clear();
        self.spotlighted.clear();

        let mut next_packet_start = 0.15f64;
        let mut last_parallel_group: Option<u32> = None;
        let mut group_start = 0.15f64;

        for op in &step.operations {
            match op {
                FlowOperation::SetLevel { scope } => {
                    if &self.active_scope != scope {
                        if animate_transitions {
                            if let Some(s) = scope {
                                self.drill_into(s.clone());
                            } else {
                                self.ascend_to(None);
                            }
                        } else {
                            self.active_scope = scope.clone();
                            let projected = self.workspace.project_scope(self.active_scope.as_ref());
                            self.current_layout = layout_scope(&projected, &self.metrics);
                            self.camera
                                .snap_to_bounds(self.current_layout.world_bounds, self.viewport);
                        }
                    }
                }
                FlowOperation::DrillInto { target } => {
                    if animate_transitions {
                        self.drill_into(target.clone());
                    } else if self.workspace.has_children(target) {
                        self.active_scope = Some(target.clone());
                        let projected = self.workspace.project_scope(self.active_scope.as_ref());
                        self.current_layout = layout_scope(&projected, &self.metrics);
                        self.camera
                            .snap_to_bounds(self.current_layout.world_bounds, self.viewport);
                    }
                    next_packet_start = next_packet_start.max(0.48);
                }
                FlowOperation::AscendTo { scope } => {
                    if animate_transitions {
                        self.ascend_to(scope.clone());
                    } else {
                        self.active_scope = scope.clone();
                        let projected = self.workspace.project_scope(self.active_scope.as_ref());
                        self.current_layout = layout_scope(&projected, &self.metrics);
                        self.camera
                            .snap_to_bounds(self.current_layout.world_bounds, self.viewport);
                    }
                    next_packet_start = next_packet_start.max(0.44);
                }
                FlowOperation::Focus { targets } => {
                    self.spotlighted = targets.iter().cloned().collect();
                    if let Some(bounds) = self.compute_bounds_for_set(&self.spotlighted) {
                        if animate_transitions {
                            self.camera.fit_bounds(
                                bounds.expand(80.0),
                                self.viewport,
                                Spring::new(0.40, 0.04),
                            );
                        } else {
                            self.camera.snap_to_bounds(bounds.expand(80.0), self.viewport);
                        }
                    }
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
                    let duration_s = 0.85;
                    self.scheduled_packets.push(ScheduledPacket {
                        from: from.clone(),
                        to: to.clone(),
                        payload: payload.clone(),
                        start_s,
                        duration_s,
                    });
                    next_packet_start = next_packet_start.max(start_s + duration_s * 0.72);
                }
                FlowOperation::MutateNode {
                    target,
                    badge,
                    accent,
                } => {
                    if let Some(b) = badge {
                        self.runtime_badges.insert(target.clone(), b.clone());
                    }
                    if let Some(a) = accent {
                        self.runtime_accents.insert(target.clone(), *a);
                    }
                }
            }
        }

        self.step_duration_s = (next_packet_start + 1.25).max(2.2);
    }

    fn compute_active_packets(&self) -> Vec<ActivePacketPose> {
        let mut active = Vec::new();
        for pkt in &self.scheduled_packets {
            if self.step_elapsed_s < pkt.start_s || self.step_elapsed_s > pkt.start_s + pkt.duration_s {
                continue;
            }
            let raw_t = ((self.step_elapsed_s - pkt.start_s) / pkt.duration_s) as f32;
            let eased_t = ease_in_out_cubic(raw_t);
            if let Some(curve) = self.resolve_packet_curve(&pkt.from, &pkt.to) {
                active.push(ActivePacketPose {
                    from: pkt.from.clone(),
                    to: pkt.to.clone(),
                    payload: pkt.payload.clone(),
                    position: curve.eval_point(eased_t),
                    tangent: curve.eval_tangent(eased_t),
                    progress: eased_t,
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
            .filter(|(k, _)| set.contains(*k))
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

fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
    }
}
