pub mod canvas_shapes;
pub mod catalog_drawer;
pub mod code_drawer;
pub mod components;
pub mod hud;
pub mod notes_drawer;
pub mod theme;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use c4_layout::{Point, Rect};
use c4_model::{
    AccentTone, C4WorkspaceModel, EntityKind, EntityLifecycleStatus, EntityPath, WorkspacePurpose,
    build_worst_case_workspace,
};
use c4_portal_choreography::{
    CanvasInsets, DirectorCommand, RenderSceneSnapshot, StageDirector,
};
use rune::{Anim, Color, Curve, Cx, Easing, El, Transition, canvas, col, el, row, text};

use crate::canvas_shapes::{build_foreground_fx_shape, build_scene_canvas_shape};
use crate::catalog_drawer::{
    StageCatalogModel, StageLoadRequest, render_catalog_drawer, render_flows_popover,
    render_theme_picker,
};
use crate::code_drawer::{
    CodeArchitectureContext, CodeCallChainHop, LoadedCodePreview, load_code_preview,
    render_code_drawer, resolve_bounded_source_path,
};
use crate::components::{
    frosted_glass_surface, frosted_hud_panel, render_entity_kind_glyph_sized,
    set_smooth_interaction_motion, tactile_accent_button, uses_smooth_interaction_motion,
};
use crate::hud::{
    TOP_BAR_HEIGHT, compute_bottom_dock_height, compute_stable_baseline_bottom_inset,
    format_child_inventory, render_bottom_dock, render_explore_launcher_pill, render_top_bar,
    truncate_text,
};
use crate::notes_drawer::{render_notes_drawer, resolve_active_notes};
use crate::theme::{
    ALL_STAGE_THEMES, C4AltitudeLevel, RADIUS_BADGE, RADIUS_CARD, RADIUS_CONTROL, RADIUS_ISLAND,
    StageThemeId, accent_badge_text_color, accent_color, active_theme, blend_color, code_mono_font,
    entity_accent, entity_badge_ink, palette, set_active_theme, ui_font, ui_tabular_font,
    with_alpha,
};

pub struct StageViewState {
    pub director: StageDirector,
    pub workspace_root: PathBuf,
    pub viewport: (f32, f32),
    pub show_explain_card: bool,
    pub code_preview: Option<LoadedCodePreview>,
    pub code_context_entity: Option<EntityPath>,
    pub code_follow_flow: bool,
    pub last_click: Option<(EntityPath, Instant)>,
    pub last_drag_point: Option<Point>,
    pub drag_origin: Option<Point>,
    pub drag_moved: bool,
    pub request_native_toggle: bool,
    pub request_open_editor: Option<String>,
    pub request_prev_history: bool,
    pub request_next_history: bool,
    pub request_load_stage: Option<StageLoadRequest>,
    pub history_position: Option<(usize, usize)>,
    pub catalog: StageCatalogModel,
    pub show_catalog_drawer: bool,
    pub catalog_tab: usize,
    pub catalog_filter: String,
    pub catalog_cursor: usize,
    pub show_notes_drawer: bool,
    pub show_flows_popover: bool,
    pub flows_cursor: usize,
    pub theme: StageThemeId,
    pub show_theme_picker: bool,
    pub theme_cursor: usize,
    pub theme_before_preview: Option<StageThemeId>,
    pub request_persist_theme: Option<StageThemeId>,
    pub request_quit: bool,
    pub is_native_window: bool,
    pub status_banner: Option<String>,
    pub status_banner_expires_at: Option<Instant>,
    pub stress_mode_active: bool,
    saved_user_workspace: Option<C4WorkspaceModel>,
}

impl StageViewState {
    pub fn new(workspace: C4WorkspaceModel, workspace_root: PathBuf, viewport: (f32, f32)) -> Self {
        let mut state = Self {
            director: StageDirector::new(workspace, viewport),
            workspace_root,
            viewport,
            show_explain_card: true,
            code_preview: None,
            code_context_entity: None,
            code_follow_flow: false,
            last_click: None,
            last_drag_point: None,
            drag_origin: None,
            drag_moved: false,
            request_native_toggle: false,
            request_open_editor: None,
            request_prev_history: false,
            request_next_history: false,
            request_load_stage: None,
            history_position: None,
            catalog: StageCatalogModel::default(),
            show_catalog_drawer: false,
            catalog_tab: 0,
            catalog_filter: String::new(),
            catalog_cursor: 0,
            show_notes_drawer: false,
            show_flows_popover: false,
            flows_cursor: 0,
            theme: StageThemeId::default(),
            show_theme_picker: false,
            theme_cursor: 0,
            theme_before_preview: None,
            request_persist_theme: None,
            request_quit: false,
            is_native_window: false,
            status_banner: None,
            status_banner_expires_at: None,
            stress_mode_active: false,
            saved_user_workspace: None,
        };
        let insets = state.desired_insets();
        state.director.snap_insets(insets);
        state
    }

    pub fn set_transient_banner(&mut self, message: impl Into<String>, ttl: Duration) {
        self.status_banner = Some(message.into());
        self.status_banner_expires_at = Some(Instant::now() + ttl);
    }

    pub fn set_persistent_banner(&mut self, message: impl Into<String>) {
        self.status_banner = Some(message.into());
        self.status_banner_expires_at = None;
    }

    pub fn clear_banner(&mut self) {
        self.status_banner = None;
        self.status_banner_expires_at = None;
    }

    pub fn expire_banner_if_due(&mut self) -> bool {
        if let Some(deadline) = self.status_banner_expires_at
            && Instant::now() >= deadline
        {
            self.clear_banner();
            return true;
        }
        false
    }

    pub fn load_external_workspace(
        &mut self,
        workspace: C4WorkspaceModel,
        workspace_root: PathBuf,
        same_file_reload: bool,
    ) {
        self.workspace_root = workspace_root;
        self.code_preview = None;
        self.code_context_entity = None;
        if !same_file_reload {
            self.show_flows_popover = false;
            self.show_notes_drawer = false;
            self.flows_cursor = 0;
        }
        if self.stress_mode_active {
            self.stress_mode_active = false;
            self.saved_user_workspace = None;
            self.clear_banner();
        }
        if same_file_reload {
            self.director
                .handle_command(DirectorCommand::ReloadWorkspace(workspace));
        } else {
            self.director
                .handle_command(DirectorCommand::ReplaceWorkspace(workspace));
        }
        self.sync_layout_insets();
    }

    pub fn toggle_stress_mode(&mut self) {
        self.code_preview = None;
        self.code_context_entity = None;
        if self.stress_mode_active {
            if let Some(restored) = self.saved_user_workspace.take() {
                self.director
                    .handle_command(DirectorCommand::ReplaceWorkspace(restored));
            }
            self.stress_mode_active = false;
            self.clear_banner();
        } else {
            self.saved_user_workspace = Some(self.director.workspace().clone());
            self.director
                .handle_command(DirectorCommand::ReplaceWorkspace(
                    build_worst_case_workspace(),
                ));
            self.stress_mode_active = true;
            self.set_persistent_banner(
                "Worst-Case UI Stress Dataset Active (Shift+B to restore)",
            );
        }
        self.sync_layout_insets();
    }

    pub fn code_sidebar_width(&self, vw: f32) -> f32 {
        if vw >= 1100.0 {
            (vw * 0.44).clamp(460.0, 660.0)
        } else if vw >= 760.0 {
            (vw * 0.46).clamp(350.0, 500.0)
        } else {
            (vw - 20.0).max(260.0)
        }
    }

    pub fn docked_code_panel_geometry(&self, vw: f32, vh: f32) -> (f32, f32, f32, f32) {
        let panel_w = self.code_sidebar_width(vw);
        let panel_x = (vw - panel_w - 10.0).max(10.0);
        let panel_y = TOP_BAR_HEIGHT + 10.0;
        let panel_h = (vh - panel_y - 12.0).max(220.0);
        (panel_x, panel_y, panel_w, panel_h)
    }

    pub fn desired_insets(&self) -> CanvasInsets {
        let snap = self.director.snapshot();
        let bottom = compute_stable_baseline_bottom_inset(self, &snap) + 12.0;
        let right = if self.code_preview.is_some() && self.viewport.0 >= 760.0 {
            self.code_sidebar_width(self.viewport.0) + 22.0
        } else {
            26.0
        };
        CanvasInsets {
            top: TOP_BAR_HEIGHT + 14.0,
            right,
            bottom,
            left: 26.0,
        }
    }

    fn resolve_entity_family_source(
        &self,
        path: &EntityPath,
    ) -> Option<(EntityPath, c4_model::SourceLocation)> {
        let ws = self.director.workspace();
        if let Some(src) = ws.entity(path).and_then(|e| e.source.clone()) {
            return Some((path.clone(), src));
        }
        if let Some((desc_path, src)) = ws
            .entities()
            .filter(|e| e.path.is_descendant_of(path))
            .find_map(|e| e.source.clone().map(|s| (e.path.clone(), s)))
        {
            return Some((desc_path, src));
        }
        for anc in path.ancestors().into_iter().rev() {
            if let Some(src) = ws.entity(&anc).and_then(|e| e.source.clone()) {
                return Some((anc, src));
            }
        }
        None
    }

    fn visible_projection_in_current_scope(&self, target: &EntityPath) -> Option<EntityPath> {
        let nodes = &self.director.current_layout().nodes;
        let mut cursor = Some(target.clone());
        while let Some(path) = cursor {
            if nodes.contains_key(&path) {
                return Some(path);
            }
            cursor = path.parent();
        }
        None
    }

    fn entity_matching_source(&self, loc: &c4_model::SourceLocation) -> Option<EntityPath> {
        self.director
            .workspace()
            .entities()
            .find(|e| e.source.as_ref() == Some(loc))
            .map(|e| e.path.clone())
    }

    fn nudge_camera_to_keep_selected_clear_of_code_sidebar(&mut self) {
        if self.code_preview.is_none() || self.viewport.0 < 760.0 {
            return;
        }
        if self.director.is_camera_or_portal_active() {
            return;
        }
        let snap = self.director.snapshot();
        let Some(ref selected) = snap.selected_node else {
            return;
        };
        let Some(node) = snap
            .nodes
            .iter()
            .find(|n| !n.is_ghost && &n.entity.path == selected)
        else {
            return;
        };
        let safe_right =
            (self.viewport.0 - self.code_sidebar_width(self.viewport.0) - 34.0).max(120.0);
        let screen_right = node.world_rect.right() * snap.camera_zoom + snap.camera_pan.x;
        if screen_right > safe_right {
            let shift_left = screen_right - safe_right;
            self.director.handle_command(DirectorCommand::PanBy {
                dx: -shift_left,
                dy: 0.0,
            });
        }
    }

    pub fn build_code_architecture_context(
        &self,
        snapshot: &RenderSceneSnapshot,
    ) -> CodeArchitectureContext {
        let ws = self.director.workspace();
        let ctx_path = self
            .code_context_entity
            .clone()
            .or_else(|| {
                self.code_preview
                    .as_ref()
                    .and_then(|p| self.entity_matching_source(&p.location))
            })
            .or_else(|| snapshot.selected_node.clone());
        let Some(ctx) = ctx_path else {
            return CodeArchitectureContext::default();
        };
        let entity = ws.entity(&ctx);
        let summary = if self.code_follow_flow && snapshot.flow_active {
            snapshot
                .narrative
                .as_ref()
                .and_then(|n| n.explain.clone())
                .or_else(|| entity.and_then(|e| e.description.clone()))
        } else {
            entity.and_then(|e| e.description.clone())
        };

        let mut callers: Vec<CodeCallChainHop> = Vec::new();
        let mut callees: Vec<CodeCallChainHop> = Vec::new();
        for rel in ws.relationships() {
            let touches_to = rel.to.is_same_or_descendant_of(&ctx);
            let touches_from = rel.from.is_same_or_descendant_of(&ctx);
            if touches_to && !touches_from {
                if !callers.iter().any(|h| h.peer_path == rel.from) && callers.len() < 6 {
                    let peer_label = ws
                        .entity(&rel.from)
                        .map(|e| e.label.clone())
                        .unwrap_or_else(|| rel.from.leaf_id().to_string());
                    let has_code = self.resolve_entity_family_source(&rel.from).is_some();
                    callers.push(CodeCallChainHop {
                        peer_path: rel.from.clone(),
                        peer_label,
                        relation_label: rel.label.clone(),
                        protocol: rel.protocol.clone(),
                        has_code,
                        is_inbound: true,
                    });
                }
            } else if touches_from && !touches_to {
                if !callees.iter().any(|h| h.peer_path == rel.to) && callees.len() < 6 {
                    let peer_label = ws
                        .entity(&rel.to)
                        .map(|e| e.label.clone())
                        .unwrap_or_else(|| rel.to.leaf_id().to_string());
                    let has_code = self.resolve_entity_family_source(&rel.to).is_some();
                    callees.push(CodeCallChainHop {
                        peer_path: rel.to.clone(),
                        peer_label,
                        relation_label: rel.label.clone(),
                        protocol: rel.protocol.clone(),
                        has_code,
                        is_inbound: false,
                    });
                }
            }
        }

        CodeArchitectureContext {
            entity_path: Some(ctx),
            entity_label: entity.map(|e| e.label.clone()),
            entity_kind: entity.map(|e| e.kind),
            entity_tech: entity.and_then(|e| e.tech.clone()),
            summary,
            callers,
            callees,
        }
    }

    pub fn sync_live_code_preview(&mut self) {
        if self.code_preview.is_none() {
            return;
        }
        let snap = self.director.snapshot();
        if self.code_follow_flow {
            let target_loc = snap
                .narrative
                .as_ref()
                .and_then(|n| n.source.clone())
                .or_else(|| {
                    snap.selected_node
                        .as_ref()
                        .and_then(|sel| self.resolve_entity_family_source(sel).map(|(_, s)| s))
                });
            if let Some(loc) = target_loc {
                if let Some(matched) = self.entity_matching_source(&loc) {
                    self.code_context_entity = Some(matched);
                }
                let unchanged = self
                    .code_preview
                    .as_ref()
                    .is_some_and(|cur| cur.location == loc);
                if !unchanged {
                    self.code_preview = Some(load_code_preview(&self.workspace_root, &loc));
                }
            }
        } else if let Some(ref ctx) = self.code_context_entity.clone()
            && let Some((_, loc)) = self.resolve_entity_family_source(ctx)
        {
            let unchanged = self
                .code_preview
                .as_ref()
                .is_some_and(|cur| cur.location == loc);
            if !unchanged {
                self.code_preview = Some(load_code_preview(&self.workspace_root, &loc));
            }
        }
    }

    pub fn sync_layout_insets(&mut self) {
        self.sync_live_code_preview();
        let insets = self.desired_insets();
        self.director.set_insets(insets);
    }

    pub fn ensure_selected_visible_above_inspector(&mut self) {
        self.sync_live_code_preview();
        let snap = self.director.snapshot();
        let dock_h = compute_bottom_dock_height(self, &snap);
        self.director.nudge_camera_to_keep_selected_above_dock(dock_h);
    }

    pub fn open_live_step_code(&mut self) {
        let step_src = self
            .director
            .snapshot()
            .narrative
            .and_then(|n| n.source);
        if let Some(src) = step_src {
            self.cancel_theme_picker();
            self.show_catalog_drawer = false;
            self.show_notes_drawer = false;
            self.show_flows_popover = false;
            self.code_follow_flow = true;
            self.code_context_entity = self.entity_matching_source(&src);
            self.code_preview = Some(load_code_preview(&self.workspace_root, &src));
            self.sync_layout_insets();
        }
    }

    pub fn open_code_for_entity(&mut self, path: &EntityPath) {
        if let Some((resolved_entity, src)) = self.resolve_entity_family_source(path) {
            self.cancel_theme_picker();
            self.show_catalog_drawer = false;
            self.show_notes_drawer = false;
            self.show_flows_popover = false;
            self.code_follow_flow = false;
            self.code_context_entity = Some(resolved_entity);
            self.code_preview = Some(load_code_preview(&self.workspace_root, &src));
            if let Some(vis) = self.visible_projection_in_current_scope(path) {
                self.director
                    .handle_command(DirectorCommand::SelectNode(Some(vis)));
            }
            self.sync_layout_insets();
            self.nudge_camera_to_keep_selected_clear_of_code_sidebar();
            self.ensure_selected_visible_above_inspector();
        }
    }

    pub fn jump_code_sidebar_to_entity(&mut self, target: EntityPath) {
        if let Some((resolved_entity, src)) = self.resolve_entity_family_source(&target) {
            self.code_follow_flow = false;
            self.code_context_entity = Some(resolved_entity);
            self.code_preview = Some(load_code_preview(&self.workspace_root, &src));
            if let Some(vis) = self.visible_projection_in_current_scope(&target) {
                self.director
                    .handle_command(DirectorCommand::SelectNode(Some(vis)));
            } else {
                self.director
                    .handle_command(DirectorCommand::FocusEntities(vec![target]));
            }
            self.sync_layout_insets();
            self.nudge_camera_to_keep_selected_clear_of_code_sidebar();
        } else if let Some(vis) = self.visible_projection_in_current_scope(&target) {
            self.director
                .handle_command(DirectorCommand::SelectNode(Some(vis)));
            self.nudge_camera_to_keep_selected_clear_of_code_sidebar();
        } else {
            self.director
                .handle_command(DirectorCommand::FocusEntities(vec![target]));
        }
    }

    pub fn handle_node_click(&mut self, path: EntityPath) {
        let now = Instant::now();
        let is_double_click = self
            .last_click
            .as_ref()
            .map(|(prev_path, prev_t)| {
                prev_path == &path && now.duration_since(*prev_t).as_millis() < 360
            })
            .unwrap_or(false);
        self.last_click = if is_double_click {
            None
        } else {
            Some((path.clone(), now))
        };

        if is_double_click {
            if self.director.workspace().has_children(&path) {
                self.code_preview = None;
                self.code_context_entity = None;
                self.director
                    .handle_command(DirectorCommand::DrillInto(path));
            } else {
                self.open_code_for_entity(&path);
            }
        } else {
            self.director
                .handle_command(DirectorCommand::SelectNode(Some(path)));
            self.nudge_camera_to_keep_selected_clear_of_code_sidebar();
            self.ensure_selected_visible_above_inspector();
        }
    }

    pub fn is_any_modal_open(&self) -> bool {
        self.show_catalog_drawer
            || self.show_notes_drawer
            || self.show_flows_popover
            || self.show_theme_picker
    }

    pub fn cycle_purpose(&mut self) {
        self.director.handle_command(DirectorCommand::CyclePurpose);
        let purpose = self.director.workspace().purpose;
        self.set_transient_banner(
            format!("Mode: {} (m to switch)", purpose.display_title()),
            Duration::from_millis(2200),
        );
    }

    pub fn toggle_notes_drawer(&mut self) {
        if self.show_notes_drawer {
            self.show_notes_drawer = false;
            return;
        }
        self.cancel_theme_picker();
        self.code_preview = None;
        self.show_catalog_drawer = false;
        self.show_flows_popover = false;
        self.show_notes_drawer = true;
    }

    pub fn open_notes_for_entity(&mut self, path: &EntityPath) {
        self.cancel_theme_picker();
        self.code_preview = None;
        self.show_catalog_drawer = false;
        self.show_flows_popover = false;
        self.director
            .handle_command(DirectorCommand::SelectNode(Some(path.clone())));
        self.show_notes_drawer = true;
    }

    pub fn handle_catalog_filter_char(&mut self, ch: char) {
        if self.catalog_filter.chars().count() < 48 {
            self.catalog_filter.push(ch);
            self.catalog_cursor = 0;
        }
    }

    pub fn toggle_catalog_tab(&mut self) {
        self.catalog_tab = (self.catalog_tab + 1) % 2;
        self.catalog_filter.clear();
        self.catalog_cursor = self
            .catalog
            .active_filtered_index(self.catalog_tab, &self.catalog_filter)
            .unwrap_or(0);
    }

    pub fn apply_theme(&mut self, theme: StageThemeId) {
        self.theme = theme;
        set_active_theme(theme);
        self.request_persist_theme = Some(theme);
    }

    pub fn cycle_theme(&mut self, delta: isize) {
        let len = ALL_STAGE_THEMES.len() as isize;
        let next_idx = (self.theme.index() as isize + delta).rem_euclid(len) as usize;
        let next = ALL_STAGE_THEMES[next_idx];
        self.apply_theme(next);
        self.set_transient_banner(
            format!("Theme: {} (t to browse all 10)", next.display_name()),
            Duration::from_millis(2400),
        );
    }

    pub fn toggle_theme_picker(&mut self) {
        if self.show_theme_picker {
            self.cancel_theme_picker();
            return;
        }
        self.code_preview = None;
        self.show_catalog_drawer = false;
        self.show_notes_drawer = false;
        self.show_flows_popover = false;
        self.theme_before_preview = Some(self.theme);
        self.theme_cursor = self.theme.index();
        self.show_theme_picker = true;
    }

    pub fn cancel_theme_picker(&mut self) {
        if let Some(prev) = self.theme_before_preview.take() {
            self.theme = prev;
            set_active_theme(prev);
        }
        self.show_theme_picker = false;
    }

    pub fn select_theme_by_index(&mut self, index: usize) {
        if let Some(&theme) = ALL_STAGE_THEMES.get(index) {
            self.apply_theme(theme);
            self.theme_before_preview = None;
            self.show_theme_picker = false;
        }
    }

    pub fn toggle_catalog_drawer(&mut self) {
        if self.show_catalog_drawer {
            self.show_catalog_drawer = false;
            self.catalog_filter.clear();
            return;
        }
        self.cancel_theme_picker();
        self.code_preview = None;
        self.show_notes_drawer = false;
        self.show_flows_popover = false;
        self.catalog_filter.clear();
        self.catalog_tab = if self.director.workspace().purpose == WorkspacePurpose::Learn
            || self.catalog.active_is_in_library_only()
        {
            1
        } else {
            0
        };
        self.catalog_cursor = self
            .catalog
            .active_filtered_index(self.catalog_tab, &self.catalog_filter)
            .unwrap_or(0);
        self.show_catalog_drawer = true;
    }

    pub fn toggle_flows_popover(&mut self) {
        if self.show_flows_popover {
            self.show_flows_popover = false;
            return;
        }
        let snap = self.director.snapshot();
        if snap.available_flows.is_empty() {
            return;
        }
        self.cancel_theme_picker();
        self.code_preview = None;
        self.show_catalog_drawer = false;
        self.show_notes_drawer = false;
        let active_id = snap.narrative.as_ref().map(|n| n.flow_id.as_str());
        self.flows_cursor = snap
            .available_flows
            .iter()
            .position(|f| Some(f.id.as_str()) == active_id)
            .unwrap_or(0);
        self.show_flows_popover = true;
    }

    pub fn move_modal_cursor(&mut self, delta: isize) {
        if self.show_theme_picker {
            let len = ALL_STAGE_THEMES.len() as isize;
            let next = (self.theme_cursor as isize + delta).rem_euclid(len) as usize;
            self.theme_cursor = next;
            let preview = ALL_STAGE_THEMES[next];
            self.theme = preview;
            set_active_theme(preview);
        } else if self.show_catalog_drawer {
            let len = self
                .catalog
                .filtered_requests(self.catalog_tab, &self.catalog_filter)
                .len();
            if len > 0 {
                let next = (self.catalog_cursor as isize + delta).rem_euclid(len as isize);
                self.catalog_cursor = next as usize;
            }
        } else if self.show_flows_popover {
            let len = self.director.snapshot().available_flows.len();
            if len > 0 {
                let next = (self.flows_cursor as isize + delta).rem_euclid(len as isize);
                self.flows_cursor = next as usize;
            }
        }
    }

    pub fn launch_flow_from_popover(&mut self, index: usize) {
        let snap = self.director.snapshot();
        if let Some(flow) = snap.available_flows.get(index) {
            if self.director.is_flow_active() {
                self.director
                    .handle_command(DirectorCommand::SwitchFlow(flow.index));
            } else {
                self.director
                    .handle_command(DirectorCommand::StartFlow(flow.index));
            }
            self.show_flows_popover = false;
            self.sync_layout_insets();
        }
    }

    pub fn handle_code_toggle_key(&mut self) {
        let snap = self.director.snapshot();
        if self.code_preview.is_some() {
            if !snap.flow_active
                && let Some((ep, _)) = snap
                    .selected_node
                    .as_ref()
                    .and_then(|sel| self.resolve_entity_family_source(sel))
                && self.code_context_entity.as_ref() != Some(&ep)
            {
                self.open_code_for_entity(&ep);
                return;
            }
            self.code_preview = None;
            self.code_context_entity = None;
            self.code_follow_flow = false;
            self.sync_layout_insets();
            return;
        }
        let selected_match = snap
            .selected_node
            .as_ref()
            .and_then(|sel| self.resolve_entity_family_source(sel));
        let step_src = snap.narrative.as_ref().and_then(|n| n.source.clone());
        let first_visible = snap
            .nodes
            .iter()
            .filter(|n| !n.is_ghost)
            .find_map(|n| n.entity.source.clone().map(|s| (n.entity.path.clone(), s)));
        let (chosen_entity, chosen_src, follow_flow) = if snap.flow_active {
            if let Some(src) = step_src {
                let matched = self.entity_matching_source(&src);
                (matched, Some(src), true)
            } else if let Some((ep, src)) = selected_match {
                (Some(ep), Some(src), true)
            } else if let Some((ep, src)) = first_visible {
                (Some(ep), Some(src), true)
            } else {
                (None, None, true)
            }
        } else if let Some((ep, src)) = selected_match {
            (Some(ep), Some(src), false)
        } else if let Some((ep, src)) = first_visible {
            (Some(ep), Some(src), false)
        } else {
            (None, None, false)
        };
        if let Some(src) = chosen_src {
            self.cancel_theme_picker();
            self.show_catalog_drawer = false;
            self.show_notes_drawer = false;
            self.show_flows_popover = false;
            self.code_follow_flow = follow_flow;
            self.code_context_entity = chosen_entity;
            self.code_preview = Some(load_code_preview(&self.workspace_root, &src));
            self.sync_layout_insets();
            self.nudge_camera_to_keep_selected_clear_of_code_sidebar();
        }
    }

    pub fn handle_enter_key(&mut self) {
        if self.show_theme_picker {
            self.select_theme_by_index(self.theme_cursor);
            return;
        }
        if self.show_catalog_drawer {
            let items = self
                .catalog
                .filtered_requests(self.catalog_tab, &self.catalog_filter);
            if let Some(req) = items.get(self.catalog_cursor).cloned() {
                self.request_load_stage = Some(req);
            }
            self.show_catalog_drawer = false;
            self.catalog_filter.clear();
            return;
        }
        if self.show_notes_drawer {
            self.show_notes_drawer = false;
            return;
        }
        if self.show_flows_popover {
            self.launch_flow_from_popover(self.flows_cursor);
            return;
        }
        if self.code_preview.is_some() {
            if let Some(selected) = self.director.snapshot().selected_node
                && self.code_context_entity.as_ref() != Some(&selected)
            {
                if self.director.workspace().has_children(&selected) {
                    self.code_preview = None;
                    self.code_context_entity = None;
                    self.sync_layout_insets();
                    self.director
                        .handle_command(DirectorCommand::DrillInto(selected));
                    return;
                } else if self.resolve_entity_family_source(&selected).is_some() {
                    self.open_code_for_entity(&selected);
                    return;
                }
            }
            self.trigger_open_selected_in_editor();
            return;
        }
        if let Some(selected) = self.director.snapshot().selected_node {
            if self.director.workspace().has_children(&selected) {
                self.code_preview = None;
                self.director
                    .handle_command(DirectorCommand::DrillInto(selected));
            } else {
                self.open_code_for_entity(&selected);
            }
        }
    }

    pub fn ascend_one_cleanly(&mut self) {
        if self.director.active_scope().is_none() {
            return;
        }
        if !self.code_follow_flow || !self.director.is_flow_active() {
            self.code_preview = None;
            self.code_context_entity = None;
            self.code_follow_flow = false;
        }
        self.sync_layout_insets();
        self.director.handle_command(DirectorCommand::AscendOne);
    }

    pub fn ascend_to_cleanly(&mut self, target_scope: Option<EntityPath>) {
        if self.director.active_scope() == target_scope.as_ref() {
            return;
        }
        if !self.code_follow_flow || !self.director.is_flow_active() {
            self.code_preview = None;
            self.code_context_entity = None;
            self.code_follow_flow = false;
        }
        self.sync_layout_insets();
        self.director
            .handle_command(DirectorCommand::AscendTo(target_scope));
    }

    pub fn zoom_step_around_center(&mut self, factor: f32) {
        let prev_scope = self.director.active_scope().cloned();
        let center = Point::new(self.viewport.0 * 0.5, self.viewport.1 * 0.5);
        self.director.handle_command(DirectorCommand::ZoomAround {
            factor,
            cursor_screen: center,
        });
        if (!self.code_follow_flow || !self.director.is_flow_active())
            && self.director.active_scope() != prev_scope.as_ref()
        {
            self.code_preview = None;
            self.code_context_entity = None;
            self.code_follow_flow = false;
            self.sync_layout_insets();
        }
    }

    pub fn handle_backspace_key(&mut self) {
        if self.show_theme_picker {
            self.cancel_theme_picker();
        } else if self.show_catalog_drawer {
            if !self.catalog_filter.is_empty() {
                self.catalog_filter.pop();
                self.catalog_cursor = 0;
            } else {
                self.show_catalog_drawer = false;
            }
        } else if self.show_notes_drawer {
            self.show_notes_drawer = false;
        } else if self.show_flows_popover {
            self.show_flows_popover = false;
        } else if self.director.is_flow_active() {
            self.director.handle_command(DirectorCommand::StepPrev);
            self.sync_layout_insets();
        } else if self.director.active_scope().is_some() {
            self.ascend_one_cleanly();
        } else if self.code_preview.is_some() {
            self.code_preview = None;
            self.code_context_entity = None;
            self.code_follow_flow = false;
            self.sync_layout_insets();
        } else if self.director.snapshot().selected_node.is_some() {
            self.director.handle_command(DirectorCommand::SelectNode(None));
        }
    }

    pub fn handle_escape_key(&mut self) -> bool {
        if self.show_theme_picker {
            self.cancel_theme_picker();
            return false;
        }
        if self.show_catalog_drawer {
            self.show_catalog_drawer = false;
            self.catalog_filter.clear();
            return false;
        }
        if self.show_notes_drawer {
            self.show_notes_drawer = false;
            return false;
        }
        if self.show_flows_popover {
            self.show_flows_popover = false;
            return false;
        }
        if self.code_preview.is_some() {
            self.code_preview = None;
            self.code_context_entity = None;
            self.code_follow_flow = false;
            self.sync_layout_insets();
            return false;
        }
        let snap = self.director.snapshot();
        if snap.selected_node.is_some() {
            self.director.handle_command(DirectorCommand::SelectNode(None));
            return false;
        }
        if snap.flow_active {
            self.director.handle_command(DirectorCommand::ExitFlow);
            self.sync_layout_insets();
            return false;
        }
        if snap.active_scope.is_some() {
            self.director.handle_command(DirectorCommand::AscendOne);
            return false;
        }
        if self.stress_mode_active {
            self.toggle_stress_mode();
            return false;
        }
        if self.status_banner.is_some() {
            self.clear_banner();
            return false;
        }
        true
    }

    pub fn trigger_open_selected_in_editor(&mut self) {
        if let Some(ref preview) = self.code_preview {
            if preview.is_valid_file {
                self.request_open_editor = Some(format!(
                    "{}:{}",
                    preview.resolved_path, preview.location.start_line
                ));
            }
            return;
        }
        if let Some(selected) = self.director.snapshot().selected_node {
            if let Some(entity) = self.director.workspace().entity(&selected) {
                if let Some(ref src) = entity.source
                    && let Ok(full) = resolve_bounded_source_path(&self.workspace_root, &src.path)
                {
                    self.request_open_editor = Some(format!("{}:{}", full.display(), src.start_line));
                }
            }
        }
    }
}

fn resolve_event_cursor(x: f32, y: f32, viewport: (f32, f32)) -> Point {
    let max_x = if viewport.0.is_finite() {
        viewport.0.max(0.0)
    } else {
        0.0
    };
    let max_y = if viewport.1.is_finite() {
        viewport.1.max(0.0)
    } else {
        0.0
    };
    if x.is_finite() && y.is_finite() && (x.abs() > 0.5 || y.abs() > 0.5) {
        Point::new(x.clamp(0.0, max_x), y.clamp(0.0, max_y))
    } else {
        Point::new(max_x * 0.5, max_y * 0.5)
    }
}

fn handle_stage_pan_drag(
    s: &mut StageViewState,
    d: &mut rune::Drag,
    clear_selection_on_click: bool,
) {
    let [wx, wy] = d.window_point();
    let cur = Point::new(wx, wy);
    match d.phase {
        rune::Phase::Down => {
            s.last_drag_point = Some(cur);
            s.drag_origin = Some(cur);
            s.drag_moved = false;
        }
        rune::Phase::Move => {
            if let Some(prev) = s.last_drag_point {
                s.director.handle_command(DirectorCommand::PanBy {
                    dx: cur.x - prev.x,
                    dy: cur.y - prev.y,
                });
            }
            if let Some(origin) = s.drag_origin {
                let dist = ((cur.x - origin.x).powi(2) + (cur.y - origin.y).powi(2)).sqrt();
                if dist > 4.0 {
                    s.drag_moved = true;
                }
            }
            s.last_drag_point = Some(cur);
        }
        _ => {
            if clear_selection_on_click && !d.cancelled() && !s.drag_moved {
                s.director.handle_command(DirectorCommand::SelectNode(None));
            }
            s.last_drag_point = None;
            s.drag_origin = None;
            s.drag_moved = false;
        }
    }
}

fn apply_canvas_wheel_zoom(s: &mut StageViewState, w: rune::WheelEvent) -> bool {
    if s.is_any_modal_open() {
        return false;
    }
    let cursor = resolve_event_cursor(w.x, w.y, s.viewport);
    let prev_scope = s.director.active_scope().cloned();
    if w.precise {
        if w.momentum && w.dy.abs() < 0.75 {
            return true;
        }
        let factor = (w.dy * 0.0055).exp().clamp(0.80, 1.25);
        if (factor - 1.0).abs() > 0.001 {
            s.director
                .handle_command(DirectorCommand::ZoomImmediateAround {
                    factor,
                    cursor_screen: cursor,
                });
        }
    } else {
        let steps = (w.dy.abs() / 36.0).clamp(1.0, 4.0);
        let factor: f32 = if w.dy > 0.0 {
            1.14_f32.powf(steps)
        } else if w.dy < 0.0 {
            0.88_f32.powf(steps)
        } else {
            1.0
        };
        if (factor - 1.0).abs() > 0.001 {
            s.director.handle_command(DirectorCommand::ZoomAround {
                factor,
                cursor_screen: cursor,
            });
        }
    }
    if (!s.code_follow_flow || !s.director.is_flow_active())
        && s.director.active_scope() != prev_scope.as_ref()
    {
        s.code_preview = None;
        s.code_follow_flow = false;
        s.sync_layout_insets();
    }
    true
}

fn apply_canvas_magnify_zoom(s: &mut StageViewState, m: rune::MagnifyEvent) -> bool {
    if s.is_any_modal_open() {
        return false;
    }
    let prev_scope = s.director.active_scope().cloned();
    let factor = (1.0 + m.delta).clamp(0.70, 1.45);
    if (factor - 1.0).abs() > 0.0005 {
        let cursor = resolve_event_cursor(m.x, m.y, s.viewport);
        s.director
            .handle_command(DirectorCommand::ZoomImmediateAround {
                factor,
                cursor_screen: cursor,
            });
    }
    if (!s.code_follow_flow || !s.director.is_flow_active())
        && s.director.active_scope() != prev_scope.as_ref()
    {
        s.code_preview = None;
        s.code_follow_flow = false;
        s.sync_layout_insets();
    }
    true
}

fn compute_altitude_surge(snapshot: &RenderSceneSnapshot) -> f32 {
    let portal_wave = if snapshot.portal_phase != c4_portal_choreography::PortalTransitionPhase::Idle
    {
        (snapshot.portal_progress.clamp(0.0, 1.0) * std::f32::consts::PI).sin()
    } else {
        0.0
    };
    let raw_surge = snapshot.scope_arrival_glow.clamp(0.0, 1.0).max(portal_wave);
    if uses_smooth_interaction_motion() {
        raw_surge
    } else {
        (raw_surge * 12.0).round() / 12.0
    }
}

fn render_altitude_top_spotlight(snapshot: &RenderSceneSnapshot, vw: f32) -> El {
    let altitude = C4AltitudeLevel::from_active_scope(snapshot.active_scope.as_ref());
    let base_accent = accent_color(altitude.accent_tone());
    let surge = compute_altitude_surge(snapshot);
    let spot_w = (vw * 0.54).clamp(300.0, 720.0);
    let spot_h = 108.0;
    let spot_x = ((vw - spot_w) * 0.5).max(0.0);
    let peak_a = if active_theme().is_light() {
        (0.14 + 0.12 * surge).min(0.32)
    } else {
        (0.18 + 0.16 * surge).min(0.40)
    };
    let mid_a = peak_a * 0.42;

    let mut spotlight = el()
        .key("stage-altitude-spotlight")
        .inert()
        .absolute(spot_x, 0.0)
        .size(spot_w, spot_h)
        .radial_gradient(
            [0.5, 0.0],
            [spot_w * 0.48, spot_h * 0.94],
            [
                (0.0, with_alpha(base_accent, peak_a)),
                (0.48, with_alpha(base_accent, mid_a)),
                (1.0, Color::TRANSPARENT),
            ],
        );
    if !uses_smooth_interaction_motion() {
        spotlight = spotlight.instant_changes();
    }
    spotlight
}

pub fn render_stage_view(state: &StageViewState, cx: &mut Cx<StageViewState>) -> El {
    set_active_theme(state.theme);
    set_smooth_interaction_motion(state.is_native_window);
    let pal = palette();
    let snapshot = state.director.snapshot();
    let win_sz = cx.window_size();
    let (vw, vh) = if win_sz.0 > 1.0 && win_sz.1 > 1.0 {
        (win_sz.0, win_sz.1)
    } else {
        (state.viewport.0.max(1.0), state.viewport.1.max(1.0))
    };
    let zoom = snapshot.camera_zoom.max(0.04);
    let pan = snapshot.camera_pan;

    let bg_shape = build_scene_canvas_shape(&snapshot, (vw, vh));
    let mut world_layer = el()
        .key("stage-world-layer")
        .instant_changes()
        .absolute(0.0, 0.0)
        .size(vw, vh)
        .on_wheel(|s: &mut StageViewState, w, _| apply_canvas_wheel_zoom(s, w))
        .on_magnify(|s: &mut StageViewState, m, _| apply_canvas_magnify_zoom(s, m))
        .child(
            canvas(bg_shape)
                .key("stage-canvas")
                .absolute(0.0, 0.0)
                .size(vw, vh)
                .pointer_buttons([
                    rune::PointerButton::Primary,
                    rune::PointerButton::Middle,
                    rune::PointerButton::Secondary,
                ])
                .on_drag(|s: &mut StageViewState, d: &mut rune::Drag, _| {
                    handle_stage_pan_drag(s, d, true);
                }),
        );

    let active_altitude = C4AltitudeLevel::from_active_scope(snapshot.active_scope.as_ref());
    let active_altitude_tone = active_altitude.accent_tone();
    let active_altitude_accent = accent_color(active_altitude_tone);
    let boundary_surge = compute_altitude_surge(&snapshot);
    let mut boundary_legend_rect: Option<Rect> = None;
    if let Some(ref boundary) = snapshot.boundary {
        if boundary.border_alpha > 0.03 {
            let bx_box = boundary.world_rect.x * zoom + pan.x;
            let by_box = boundary.world_rect.y * zoom + pan.y;
            let bw_box = boundary.world_rect.width * zoom;
            let bh_box = boundary.world_rect.height * zoom;
            let b_radius = 18.0 * zoom.clamp(0.55, 1.35);
            let mut boundary_glow = el()
                .key("scope-boundary-glow")
                .inert()
                .absolute(bx_box, by_box)
                .size(bw_box, bh_box)
                .radius(b_radius)
                .continuous_corners()
                .shadow_outside()
                .shadow(
                    0.0,
                    36.0 + 10.0 * boundary_surge,
                    with_alpha(
                        active_altitude_accent,
                        (0.20 + 0.16 * boundary_surge) * boundary.border_alpha,
                    ),
                );
            if !uses_smooth_interaction_motion() {
                boundary_glow = boundary_glow.instant_changes();
            }
            world_layer = world_layer.child(boundary_glow);

            let badge_label = active_altitude.boundary_badge_label();
            let legend_font_sz = (11.5 * zoom.powf(0.80)).clamp(9.4, 13.8);
            let badge_font_sz = (legend_font_sz - 1.5).max(8.4);
            let legend_h = (legend_font_sz * 1.42 + 8.0).round();
            let max_legend_w = (bw_box - 28.0).max(140.0);
            let est_badge_w = state
                .director
                .measure_text_width(badge_label, badge_font_sz, true, false)
                + 14.0;
            let est_title_w = state
                .director
                .measure_text_width(&boundary.label, legend_font_sz, true, false);
            let est_legend_w = (est_badge_w + est_title_w + 26.0).min(max_legend_w);
            let bx = bx_box + (16.0 * zoom).clamp(10.0, 20.0);
            let by = by_box - legend_h * 0.5;
            boundary_legend_rect = Some(Rect::new(bx, by, est_legend_w, legend_h).expand(3.0));
            let legend_fill = blend_color(
                pal.canvas_bg,
                pal.surface_elevated,
                0.86,
                0.98 * boundary.border_alpha,
            );
            world_layer = world_layer.child(
                row()
                    .key("boundary-legend")
                    .absolute(bx, by)
                    .max_w(max_legend_w)
                    .inert()
                    .items_center()
                    .gap(7.0)
                    .px(8.0)
                    .py(3.5)
                    .radius(RADIUS_BADGE + 2.0)
                    .continuous_corners()
                    .fill(legend_fill)
                    .border(
                        1.0,
                        with_alpha(active_altitude_accent, 0.58 * boundary.border_alpha),
                    )
                    .shadow(
                        0.0,
                        12.0,
                        with_alpha(active_altitude_accent, 0.22 * boundary.border_alpha),
                    )
                    .child(
                        el().px(6.0)
                            .py(1.5)
                            .radius(RADIUS_BADGE)
                            .continuous_corners()
                            .fill(with_alpha(
                                active_altitude_accent,
                                0.22 * boundary.border_alpha,
                            ))
                            .border(
                                1.0,
                                with_alpha(active_altitude_accent, 0.55 * boundary.border_alpha),
                            )
                            .child(
                                text(badge_label)
                                    .font(ui_font(badge_font_sz, 670.0))
                                    .color(with_alpha(
                                        accent_badge_text_color(active_altitude_tone),
                                        boundary.border_alpha,
                                    )),
                            ),
                    )
                    .child(
                        text(boundary.label.clone())
                            .truncate()
                            .font(ui_font(legend_font_sz, 620.0))
                            .color(with_alpha(pal.text_primary, boundary.border_alpha)),
                    ),
            );
        }
    }

    let focus_filtering_labels = snapshot.flow_active
        || snapshot.selected_node.is_some()
        || snapshot.hovered_node.is_some();

    let scope_tag = snapshot
        .active_scope
        .as_ref()
        .map(|s| s.as_str())
        .unwrap_or("root");

    let mut node_screen_rects: Vec<Rect> = snapshot
        .nodes
        .iter()
        .filter(|n| !n.is_ghost && n.opacity > 0.08)
        .map(|n| {
            let cx = (n.world_rect.x + n.world_rect.width * 0.5) * zoom + pan.x;
            let cy = (n.world_rect.y + n.world_rect.height * 0.5) * zoom + pan.y;
            let sw = n.world_rect.width * zoom * n.scale;
            let sh = n.world_rect.height * zoom * n.scale;
            Rect::new(cx - sw * 0.5, cy - sh * 0.5, sw, sh).expand(3.5 * zoom.clamp(0.6, 1.0))
        })
        .collect();
    if let Some(leg_rect) = boundary_legend_rect {
        node_screen_rects.push(leg_rect);
    }

    let screen_overlap_area = |a: &Rect, b: &Rect| -> f32 {
        let ox = (a.right().min(b.right()) - a.x.max(b.x)).max(0.0);
        let oy = (a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0.0);
        ox * oy
    };

    let mut ordered_edge_indices: Vec<usize> = (0..snapshot.edges.len()).collect();
    ordered_edge_indices.sort_by_key(|&idx| {
        let e = &snapshot.edges[idx];
        let tier = if e.active_payload.is_some() {
            0u8
        } else if e.highlighted {
            1u8
        } else {
            2u8
        };
        (tier, idx)
    });

    let mut placed_label_rects: Vec<Rect> = Vec::with_capacity(snapshot.edges.len());
    let mut idle_edge_labels: Vec<El> = Vec::new();
    let mut highlighted_edge_labels: Vec<El> = Vec::new();
    let zoom_s = zoom.clamp(0.65, 1.1);

    for idx in ordered_edge_indices {
        let edge = &snapshot.edges[idx];
        let is_flow_callout = edge.active_payload.is_some();
        let zoom_visibility = if edge.highlighted || is_flow_callout {
            1.0
        } else {
            ((zoom - 0.28) / 0.14).clamp(0.0, 1.0)
        };
        let pill_alpha = edge.opacity * edge.label_opacity * zoom_visibility;
        if pill_alpha < 0.03 {
            continue;
        }
        let raw_text = edge.active_payload.as_deref().unwrap_or(&edge.label);
        if raw_text.is_empty() && edge.aggregated_call_count <= 1 {
            continue;
        }
        if focus_filtering_labels && !edge.highlighted && !is_flow_callout {
            continue;
        }

        let p0_x = edge.curve.p0.x * zoom + pan.x;
        let p0_y = edge.curve.p0.y * zoom + pan.y;
        let p3_x = edge.curve.p3.x * zoom + pan.x;
        let p3_y = edge.curve.p3.y * zoom + pan.y;
        let span_dx = (p3_x - p0_x).abs();
        let span_dy = (p3_y - p0_y).abs();
        let is_mostly_horizontal = span_dx >= span_dy * 1.1;

        let (font_sz, pad_x, pad_y) = if is_flow_callout {
            ((12.8 * zoom.sqrt()).clamp(11.0, 14.2), 7.5, 3.5)
        } else if edge.highlighted {
            ((12.0 * zoom.powf(0.65)).clamp(10.2, 13.4), 7.0, 3.2)
        } else {
            (
                (11.8 * zoom.powf(0.76)).clamp(8.8, 12.4),
                (6.8 * zoom).clamp(4.5, 7.0),
                (3.0 * zoom).clamp(2.0, 3.2),
            )
        };
        let proto_font_sz = (font_sz - 1.0).max(8.4);

        let max_chars = if is_flow_callout {
            38
        } else if edge.highlighted {
            32
        } else {
            let cap = if zoom >= 0.82 { 24 } else { 20 };
            let span_fit = ((span_dx.max(span_dy) - 24.0) / (font_sz * 0.54))
                .floor()
                .max(14.0) as usize;
            span_fit.clamp(14, cap)
        };
        let compact_label = truncate_text(raw_text, max_chars);
        let show_proto = if is_flow_callout {
            span_dx >= 190.0
        } else if edge.highlighted {
            zoom >= 0.68
        } else {
            zoom >= 0.88 && span_dx >= 175.0
        };

        let main_w = state.director.measure_text_width(
            &compact_label,
            font_sz,
            edge.highlighted || is_flow_callout,
            is_flow_callout,
        );
        let dot_indicator_w = if is_flow_callout { 10.5 } else { 0.0 };
        let extra_tag = if !is_flow_callout && edge.aggregated_call_count > 1 {
            Some(format!("+{}", edge.aggregated_call_count - 1))
        } else if show_proto {
            edge.protocol.clone()
        } else {
            None
        };
        let extra_w = extra_tag
            .as_deref()
            .map(|t| state.director.measure_text_width(t, proto_font_sz, false, true) + 12.0)
            .unwrap_or(0.0);

        let total_w = main_w + dot_indicator_w + extra_w + pad_x * 2.0 + 2.0;
        let total_h = (font_sz * 1.32).round() + pad_y * 2.0;
        let anchor_x = edge.label_anchor.x * zoom + pan.x;
        let anchor_y = edge.label_anchor.y * zoom + pan.y;

        let (mut lx, mut ly) = if is_flow_callout {
            let (tx, mut ty) = if is_mostly_horizontal {
                let mut target_y = anchor_y - total_h - 9.0 * zoom.clamp(0.78, 1.15);
                let mut target_x = anchor_x - total_w * 0.5;
                if total_w + 14.0 <= span_dx {
                    let min_x = p0_x.min(p3_x) + 7.0;
                    let max_x = (p0_x.max(p3_x) - total_w - 7.0).max(min_x);
                    target_x = target_x.clamp(min_x, max_x);
                } else if let Some(min_card_top) = snapshot
                    .nodes
                    .iter()
                    .filter(|n| {
                        !n.is_ghost && (n.entity.path == edge.from || n.entity.path == edge.to)
                    })
                    .map(|n| n.world_rect.y * zoom + pan.y)
                    .reduce(f32::min)
                {
                    target_y = target_y.min(min_card_top - total_h - 8.0);
                }
                (target_x, target_y)
            } else {
                let target_x = anchor_x + 13.0 * zoom.clamp(0.80, 1.15);
                let target_y = anchor_y - total_h * 0.5;
                (target_x, target_y)
            };
            for placed in &placed_label_rects {
                let cur_rect = Rect::new(tx, ty, total_w, total_h);
                if cur_rect.intersects(&placed.expand(2.0)) {
                    let up_y = placed.y - total_h - 4.0;
                    let down_y = placed.bottom() + 4.0;
                    if up_y >= TOP_BAR_HEIGHT + 8.0 {
                        ty = up_y;
                    } else {
                        ty = down_y;
                    }
                }
            }
            (tx, ty)
        } else {
            let initial_x = anchor_x - total_w * 0.5;
            let initial_y = anchor_y - total_h * 0.5;
            let initial_rect = Rect::new(initial_x, initial_y, total_w, total_h);
            let eval_overlap_cost = |rect: &Rect| -> (f32, f32) {
                let mut lbl_ov = 0.0f32;
                for placed in &placed_label_rects {
                    lbl_ov += screen_overlap_area(rect, &placed.expand(3.0));
                }
                let mut card_ov = 0.0f32;
                for obs in &node_screen_rects {
                    card_ov += screen_overlap_area(rect, obs);
                }
                (lbl_ov, card_ov)
            };
            let (init_lbl_ov, init_card_ov) = eval_overlap_cost(&initial_rect);
            if init_lbl_ov <= 0.5 && init_card_ov <= 0.5 {
                (initial_x, initial_y)
            } else {
                let mut best_x = initial_x;
                let mut best_y = initial_y;
                let mut best_score = init_lbl_ov * 60.0 + init_card_ov * 40.0;
                let mut best_curve_y = anchor_y;
                let t_samples = [0.50f32, 0.40, 0.60, 0.31, 0.69, 0.24, 0.76];
                let n_samples = [0.0f32, -13.0 * zoom_s, 13.0 * zoom_s];
                for &t in &t_samples {
                    let pt = edge.curve.eval_point(t);
                    let tan = edge.curve.eval_tangent(t);
                    let sx = pt.x * zoom + pan.x;
                    let sy = pt.y * zoom + pan.y;
                    let nx = -tan.y;
                    let ny = tan.x;
                    for &n_px in &n_samples {
                        let cx = sx + nx * n_px;
                        let cy = sy + ny * n_px;
                        let cand_x = cx - total_w * 0.5;
                        let cand_y = cy - total_h * 0.5;
                        let cand_rect = Rect::new(cand_x, cand_y, total_w, total_h);
                        let (l_ov, c_ov) = eval_overlap_cost(&cand_rect);
                        let dist = ((cx - anchor_x).powi(2) + (cy - anchor_y).powi(2)).sqrt();
                        let score = l_ov * 60.0 + c_ov * 40.0 + dist * 0.12 + n_px.abs() * 0.35;
                        if score < best_score {
                            best_score = score;
                            best_x = cand_x;
                            best_y = cand_y;
                            best_curve_y = sy;
                        }
                    }
                }
                let mut cur_rect = Rect::new(best_x, best_y, total_w, total_h);
                let (mut cur_l_ov, mut cur_c_ov) = eval_overlap_cost(&cur_rect);
                if cur_l_ov > 0.5 {
                    for placed in &placed_label_rects {
                        let expanded = placed.expand(3.0);
                        if cur_rect.intersects(&expanded) {
                            let oy = (cur_rect.bottom().min(expanded.bottom())
                                - cur_rect.y.max(expanded.y))
                            .max(0.0);
                            let max_nudge = 18.0 * zoom_s;
                            for dir in [-1.0f32, 1.0f32] {
                                let cand_y = best_y + dir * (oy + 2.0);
                                if (cand_y + total_h * 0.5 - best_curve_y).abs() <= max_nudge {
                                    let cand_rect = Rect::new(best_x, cand_y, total_w, total_h);
                                    let (nl, nc) = eval_overlap_cost(&cand_rect);
                                    if nl * 60.0 + nc * 40.0 < cur_l_ov * 60.0 + cur_c_ov * 40.0 {
                                        best_y = cand_y;
                                        cur_rect = cand_rect;
                                        cur_l_ov = nl;
                                        cur_c_ov = nc;
                                    }
                                }
                            }
                        }
                    }
                }
                if !edge.highlighted
                    && (cur_l_ov > 16.0 || cur_c_ov > total_w * total_h * 0.18)
                {
                    continue;
                }
                (best_x, best_y)
            }
        };

        if is_flow_callout {
            if anchor_x < -96.0
                || anchor_x > vw + 96.0
                || anchor_y < -48.0
                || anchor_y > vh + 48.0
            {
                continue;
            }
            lx = lx.clamp(10.0, (vw - total_w - 10.0).max(10.0));
            ly = ly.max(TOP_BAR_HEIGHT + 8.0);
        } else if lx + total_w < -36.0
            || lx > vw + 36.0
            || ly + total_h < -36.0
            || ly > vh + 36.0
        {
            continue;
        }

        placed_label_rects.push(Rect::new(lx, ly, total_w, total_h));

        let glow = edge.transit_glow.clamp(0.0, 1.0);
        let pill_fill = if is_flow_callout {
            blend_color(
                pal.surface_elevated,
                pal.edge_highlight,
                0.09 + 0.10 * glow,
                0.97 * pill_alpha,
            )
        } else if edge.highlighted {
            blend_color(pal.canvas_bg, pal.surface_elevated, 0.88, 0.98 * pill_alpha)
        } else {
            blend_color(pal.canvas_bg, pal.surface_elevated, 0.74, 0.98 * pill_alpha)
        };
        let pill_border = if is_flow_callout {
            with_alpha(
                pal.edge_highlight,
                (0.76 + 0.22 * glow).min(0.99) * pill_alpha,
            )
        } else if edge.highlighted {
            with_alpha(pal.edge_highlight, 0.72 * pill_alpha)
        } else {
            with_alpha(pal.hairline_subtle, 0.92 * pill_alpha)
        };

        let mut pill = row()
            .key(format!(
                "edge-lbl-{scope_tag}-{}-{}-{idx}",
                edge.from.as_str(),
                edge.to.as_str()
            ))
            .absolute(lx, ly)
            .inert()
            .items_center()
            .gap(5.0)
            .px(pad_x)
            .py(pad_y)
            .radius(RADIUS_BADGE + 1.5)
            .continuous_corners()
            .fill(pill_fill)
            .border(if is_flow_callout { 1.25 } else { 1.0 }, pill_border)
            .shadow(4.0, 12.0, with_alpha(pal.shadow_ambient, pill_alpha));

        if is_flow_callout {
            pill = pill
                .shadow(
                    0.0,
                    14.0 + 6.0 * glow,
                    with_alpha(pal.edge_highlight, (0.16 + 0.20 * glow) * pill_alpha),
                )
                .child(
                    el().size(5.5, 5.5)
                        .radius(3.0)
                        .fill(with_alpha(pal.packet_core, pill_alpha)),
                );
        }

        let idle_ink = blend_color(pal.text_primary, pal.text_secondary, 0.42, 1.0);
        pill = pill.child(
            text(compact_label)
                .font(if is_flow_callout {
                    code_mono_font(font_sz, 600.0)
                } else {
                    ui_font(font_sz, if edge.highlighted { 590.0 } else { 520.0 })
                })
                .color(if edge.highlighted || is_flow_callout {
                    with_alpha(pal.text_primary, pill_alpha)
                } else {
                    with_alpha(idle_ink, pill_alpha)
                }),
        );

        if let Some(tag) = extra_tag {
            pill = pill.child(
                el().px(4.5)
                    .py(1.0)
                    .radius(3.5)
                    .continuous_corners()
                    .fill(with_alpha(
                        if edge.highlighted || is_flow_callout {
                            pal.edge_highlight
                        } else {
                            pal.control_hover_fill
                        },
                        if edge.highlighted || is_flow_callout {
                            0.20
                        } else {
                            0.85
                        } * pill_alpha,
                    ))
                    .child(
                        text(tag)
                            .font(code_mono_font(proto_font_sz, 540.0))
                            .color(if edge.highlighted || is_flow_callout {
                                with_alpha(pal.edge_highlight, pill_alpha)
                            } else {
                                with_alpha(pal.text_muted, pill_alpha)
                            }),
                    ),
            );
        }

        if edge.highlighted {
            highlighted_edge_labels.push(pill);
        } else {
            idle_edge_labels.push(pill);
        }
    }

    for lbl in idle_edge_labels {
        world_layer = world_layer.child(lbl);
    }

    let portal_transitioning =
        snapshot.portal_phase != c4_portal_choreography::PortalTransitionPhase::Idle;
    for (node_idx, node) in snapshot.nodes.iter().enumerate() {
        let accent = entity_accent(node.entity.kind, node.runtime_accent);
        let badge_ink = entity_badge_ink(node.entity.kind, node.runtime_accent);
        let cx_pos = (node.world_rect.x + node.world_rect.width * 0.5) * zoom + pan.x;
        let cy_pos = (node.world_rect.y + node.world_rect.height * 0.5) * zoom + pan.y;
        let sw = node.world_rect.width * zoom * node.scale;
        let sh = node.world_rect.height * zoom * node.scale;

        let cw = node.canonical_rect.width.max(1.0);
        let ch = node.canonical_rect.height.max(1.0);
        let render_scale = (sw / cw).min(sh / ch).max(0.05);
        let s = render_scale;
        let q_scale = (render_scale * 20.0).round().max(4.0) * 0.05;
        let title_boost = if portal_transitioning {
            1.0
        } else {
            (0.80 / q_scale).clamp(1.0, 1.92)
        };
        let chip_boost = if portal_transitioning {
            1.0
        } else if node.child_count > 0 && node.entity.source.is_some() {
            (0.73 / q_scale).clamp(1.0, 1.38)
        } else {
            (0.80 / q_scale).clamp(1.0, 1.62)
        };
        let desc_boost = if portal_transitioning {
            1.0
        } else {
            (0.76 / q_scale).clamp(1.0, 1.36)
        };
        let raw_title_font_sz = ((15.6 * title_boost) * 2.0).round() * 0.5;
        let chip_font_sz = ((10.6 * chip_boost) * 2.0).round() * 0.5;
        let cta_font_sz = ((10.8 * chip_boost) * 2.0).round() * 0.5;
        let desc_font_sz = ((12.5 * desc_boost) * 2.0).round() * 0.5;
        let tech_font_sz = ((10.9 * desc_boost) * 2.0).round() * 0.5;
        let desc_reveal = if portal_transitioning {
            ((sh - 56.0) / 18.0).clamp(0.0, 1.0)
        } else {
            ((render_scale - 0.46) / 0.14).clamp(0.0, 1.0)
        };
        let mut desc_max_lines = if render_scale >= 1.05 {
            5
        } else if render_scale >= 0.78 {
            3
        } else {
            2
        };
        let todo_reveal = if portal_transitioning {
            0.0
        } else {
            ((render_scale - 1.02) / 0.16).clamp(0.0, 1.0)
        };
        let poster_mode = !portal_transitioning && desc_reveal < 0.05;

        let title_alpha = if !portal_transitioning {
            node.opacity
        } else {
            ((sh - 15.0) / 18.0).clamp(0.0, 1.0) * node.opacity
        };
        if title_alpha < 0.02 {
            continue;
        }

        let detail_alpha = if !portal_transitioning {
            node.opacity
        } else {
            ((sh - 34.0) / 18.0).clamp(0.0, 1.0) * node.opacity
        };

        let v_pad = if poster_mode { 9.5 } else { 11.0 };
        let v_gap = if poster_mode { 6.0 } else { 5.0 };
        let has_header = detail_alpha > 0.04;
        let header_h = if has_header {
            22.0_f32.max(chip_font_sz * 1.42 + 5.0) + v_gap
        } else {
            0.0
        };
        let has_tech = detail_alpha > 0.04
            && node
                .entity
                .tech
                .as_ref()
                .is_some_and(|t| !t.trim().is_empty());
        let tech_h = if has_tech {
            (tech_font_sz * 1.35 + 5.0).max(20.0) + v_gap
        } else {
            0.0
        };
        let has_badge = detail_alpha > 0.04
            && node
                .runtime_badge
                .as_ref()
                .is_some_and(|b| !b.trim().is_empty());
        let badge_h = if has_badge { 22.5 + v_gap } else { 0.0 };
        let has_desc = detail_alpha > 0.04
            && desc_reveal > 0.04
            && node
                .entity
                .description
                .as_ref()
                .is_some_and(|d| !d.trim().is_empty());
        let avail_body_h = (ch - v_pad * 2.0 - header_h - tech_h - badge_h).max(18.0);
        let inner_text_w = (cw - 26.0).max(96.0);
        let est_title_w = state
            .director
            .measure_text_width(&node.entity.label, raw_title_font_sz, true, false)
            * 1.08;
        let wraps_two_lines = est_title_w > inner_text_w;
        let title_font_sz = if poster_mode {
            let max_title_sz = if wraps_two_lines {
                (avail_body_h - 2.0) / 2.60
            } else {
                (avail_body_h - 2.0) / 1.34
            };
            ((raw_title_font_sz.min(max_title_sz.max(13.5))) * 2.0).floor() * 0.5
        } else {
            let min_desc_h = if has_desc {
                desc_font_sz * 1.38 + v_gap
            } else {
                0.0
            };
            let title_budget = (avail_body_h - min_desc_h).max(18.0);
            let max_title_sz = if wraps_two_lines {
                title_budget / 2.56
            } else {
                title_budget / 1.32
            };
            ((raw_title_font_sz.min(max_title_sz.max(13.0))) * 2.0).floor() * 0.5
        };
        if has_desc {
            let title_used_h = title_font_sz * if wraps_two_lines { 2.52 } else { 1.30 };
            let avail_desc_h = (avail_body_h - title_used_h - v_gap).max(0.0);
            let fit_lines = (avail_desc_h / (desc_font_sz * 1.36)).floor().max(0.0) as usize;
            desc_max_lines = desc_max_lines.min(fit_lines);
        }

        let quant_screen_font = |pt: f32| -> f32 { ((pt * 4.0).round() * 0.25).clamp(5.5, 48.0) };
        let card_w = (cw * s).max(8.0);
        let card_h = (ch * s).max(8.0);
        let card_radius = (RADIUS_CARD * s).clamp(4.0, 26.0);
        let s_px = (13.0 * s).max(2.5);
        let s_v_pad = (v_pad * s).max(2.0);
        let s_v_gap = (v_gap * s).max(1.5);
        let s_title_font_sz = quant_screen_font(title_font_sz * s);
        let s_chip_font_sz = quant_screen_font(chip_font_sz * s);
        let s_cta_font_sz = quant_screen_font(cta_font_sz * s);
        let s_desc_font_sz = quant_screen_font(desc_font_sz * s);
        let s_tech_font_sz = quant_screen_font(tech_font_sz * s);
        let s_badge_rad = (RADIUS_BADGE * s).clamp(2.5, 10.0);
        let s_pill_rad = ((RADIUS_CONTROL - 1.0) * s).clamp(3.0, 11.0);
        let s_pill_min_h = (22.0 * chip_boost.min(1.22) * s).max(12.0);
        let shadow_s = s.clamp(0.45, 1.35);

        let card_key = if node.is_ghost {
            format!("ghost-node-{node_idx}-{}", node.entity.path.as_str())
        } else {
            format!("node-{}", node.entity.path.as_str())
        };

        let impact_flash = node.arrival_flash.clamp(0.0, 1.0);
        let emit_flash = node.departure_flash.clamp(0.0, 1.0);
        let land_glow = (node.landing_pulse.clamp(0.0, 1.0) * std::f32::consts::PI)
            .sin()
            .clamp(0.0, 1.0);
        let target_glow = node.target_highlight.clamp(0.0, 1.0);
        let fill_base = if node.is_external_neighbor {
            pal.surface_neighbor
        } else if node.is_selected {
            pal.surface_elevated
        } else {
            pal.surface
        };
        let base_tint = if node.is_selected { 0.11 } else { 0.055 };
        let card_fill_rest = blend_color(
            fill_base,
            accent,
            (base_tint
                + 0.13 * impact_flash
                + 0.04 * emit_flash
                + 0.11 * land_glow
                + 0.16 * target_glow)
                .min(0.34),
            node.opacity,
        );
        let highlight_boost = impact_flash.max(land_glow * 0.75).max(target_glow * 0.95);
        let card_fill = if highlight_boost > 0.01 {
            blend_color(
                card_fill_rest,
                pal.edge_highlight,
                0.09 * highlight_boost,
                1.0,
            )
        } else {
            card_fill_rest
        };
        let card_hover_fill = blend_color(pal.surface_elevated, accent, 0.135, node.opacity);
        let card_press_fill = blend_color(pal.surface_elevated, accent, 0.19, node.opacity);
        let sheen_strength = (if node.is_selected {
            0.145
        } else if node.is_hovered {
            0.125
        } else {
            0.07
        }) + 0.17 * impact_flash
            + 0.05 * emit_flash
            + 0.14 * land_glow
            + 0.18 * target_glow;
        let card_sheen = with_alpha(accent, sheen_strength.min(0.42) * node.opacity);

        let (base_border_w, base_border_col) = if node.is_selected || node.is_spotlighted {
            (1.5, with_alpha(accent, 0.92 * node.opacity))
        } else if node.is_external_neighbor {
            (
                1.0,
                blend_color(pal.hairline_subtle, accent, 0.22, 0.78 * node.opacity),
            )
        } else {
            (
                1.0,
                blend_color(pal.hairline_subtle, accent, 0.30, 0.92 * node.opacity),
            )
        };
        let border_w = (base_border_w
            + 0.65 * impact_flash
            + 0.25 * emit_flash
            + 0.55 * land_glow
            + 0.75 * target_glow)
            .min(2.2);
        let border_col = if highlight_boost > 0.01 {
            let energized = blend_color(accent, pal.edge_highlight, 0.48, 0.99 * node.opacity);
            blend_color(
                base_border_col,
                energized,
                (0.90 * highlight_boost).min(0.98),
                1.0,
            )
        } else if emit_flash > 0.01 {
            blend_color(
                base_border_col,
                with_alpha(accent, 0.88 * node.opacity),
                0.45 * emit_flash,
                1.0,
            )
        } else {
            base_border_col
        };
        let card_hover_border = with_alpha(accent, 0.84 * node.opacity);
        let card_press_border = with_alpha(accent, 0.96 * node.opacity);

        let mut card_body = col()
            .key(card_key)
            .absolute(cx_pos - card_w * 0.5, cy_pos - card_h * 0.5)
            .w(card_w)
            .h(card_h)
            .clip_rounded(card_radius)
            .px(s_px)
            .py(s_v_pad)
            .gap(s_v_gap)
            .radius(card_radius)
            .continuous_corners()
            .fill(card_fill)
            .gradient(card_sheen, Color::TRANSPARENT)
            .border(border_w, border_col)
            .shadow(
                10.0 * shadow_s,
                26.0 * shadow_s,
                with_alpha(pal.shadow_key, node.opacity),
            )
            .shadow(
                2.0 * shadow_s,
                6.0 * shadow_s,
                with_alpha(pal.shadow_ambient, node.opacity),
            );
        if poster_mode {
            card_body = card_body.justify_between();
        }

        if node.is_selected
            || node.is_spotlighted
            || impact_flash > 0.02
            || land_glow > 0.02
            || target_glow > 0.02
        {
            let glow_energy = impact_flash.max(land_glow * 0.9).max(target_glow);
            let halo_alpha = if target_glow > 0.05 {
                (0.32 + 0.30 * target_glow).min(0.62)
            } else if node.is_selected || node.is_spotlighted {
                (0.30 + 0.26 * glow_energy).min(0.56)
            } else {
                0.42 * glow_energy
            };
            let blur_r = if target_glow > 0.05 { 28.0 } else { 24.0 };
            card_body = card_body.shadow(
                0.0,
                blur_r * shadow_s,
                with_alpha(accent, halo_alpha * node.opacity),
            );
        } else if node.is_hovered {
            card_body = card_body.shadow(
                0.0,
                18.0 * shadow_s,
                with_alpha(accent, 0.22 * node.opacity),
            );
        }
        let dash_s = s.clamp(0.65, 1.3);
        if node.is_external_neighbor {
            card_body = card_body.border_dash(6.0 * dash_s, 4.5 * dash_s);
        } else if node.entity.status == EntityLifecycleStatus::Proposed {
            card_body = card_body
                .border(
                    1.4,
                    with_alpha(accent_color(AccentTone::Emerald), 0.78 * node.opacity),
                )
                .border_dash(7.0 * dash_s, 4.0 * dash_s);
        }

        if !node.is_ghost {
            let click_path = node.entity.path.clone();
            let hover_path = node.entity.path.clone();
            card_body = card_body
                .cursor(rune::Cursor::Pointer)
                .hover_fill(card_hover_fill)
                .hover_border(card_hover_border)
                .press_fill(card_press_fill)
                .press_border(card_press_border);
            card_body = if uses_smooth_interaction_motion() {
                card_body
                    .hover_motion(
                        Curve::tween(0.09, Easing::EASE_OUT),
                        Curve::tween(0.11, Easing::EASE_OUT),
                    )
                    .press_motion(
                        Curve::tween(0.08, Easing::EASE_OUT),
                        Curve::tween(0.14, Easing::EASE_OUT),
                    )
            } else {
                card_body
                    .hover_motion(Anim::INSTANT, Anim::INSTANT)
                    .press_motion(Anim::INSTANT, Anim::INSTANT)
            };
            card_body = card_body
                .on_press(move |s: &mut StageViewState| {
                    s.handle_node_click(click_path.clone());
                })
                .on_drag(|s: &mut StageViewState, d: &mut rune::Drag, _| {
                    handle_stage_pan_drag(s, d, false);
                })
                .on_hover_change(move |s: &mut StageViewState, entered, _| {
                    if entered {
                        s.director
                            .handle_command(DirectorCommand::HoverNode(Some(hover_path.clone())));
                    } else if s.director.snapshot().hovered_node.as_ref() == Some(&hover_path) {
                        s.director.handle_command(DirectorCommand::HoverNode(None));
                    }
                });
        }

        if detail_alpha > 0.04 {
            let kind_glyph_sz = (12.5 * chip_boost * s).clamp(7.5, 22.0);
            let kind_chip = row()
                .items_center()
                .gap((4.2 * s).max(1.5))
                .px((6.0 * s).max(2.5))
                .py((2.0 * s).max(1.0))
                .radius(s_badge_rad)
                .continuous_corners()
                .fill(with_alpha(accent, 0.14 * detail_alpha))
                .border(1.0, with_alpha(accent, 0.30 * detail_alpha))
                .child(render_entity_kind_glyph_sized(
                    node.entity.kind,
                    with_alpha(badge_ink, detail_alpha),
                    kind_glyph_sz,
                ))
                .child(
                    text(node.entity.kind.badge_label())
                        .font(ui_font(s_chip_font_sz, 610.0))
                        .color(with_alpha(badge_ink, detail_alpha)),
                );

            let mut header_left = row()
                .items_center()
                .gap((5.0 * s).max(2.0))
                .shrink()
                .min_w(0.0)
                .child(kind_chip);

            let min_cw_for_inventory = if node.entity.source.is_some() {
                296.0
            } else if node.entity.todos.is_empty() {
                264.0
            } else {
                284.0
            };
            if node.child_count > 0 && cw >= min_cw_for_inventory && sw >= 168.0 {
                header_left = header_left.child(
                    text(format_child_inventory(node.entity.level, node.child_count))
                        .truncate()
                        .font(ui_tabular_font(
                            quant_screen_font(10.4 * chip_boost * s),
                            510.0,
                        ))
                        .color(with_alpha(pal.text_secondary, detail_alpha * 0.90)),
                );
            }
            if let Some(status_label) = node.entity.status.badge_label()
                && cw >= 230.0
            {
                let status_tone = node.entity.status.accent();
                let status_col = accent_color(status_tone);
                header_left = header_left.child(
                    el().px((5.0 * s).max(2.0))
                        .py((1.5 * s).max(0.8))
                        .radius((4.0 * s).clamp(2.5, 8.0))
                        .continuous_corners()
                        .fill(with_alpha(status_col, 0.16 * detail_alpha))
                        .border(1.0, with_alpha(status_col, 0.42 * detail_alpha))
                        .child(
                            text(status_label)
                                .font(ui_font(
                                    quant_screen_font(9.8 * chip_boost * s),
                                    630.0,
                                ))
                                .color(with_alpha(
                                    accent_badge_text_color(status_tone),
                                    detail_alpha,
                                )),
                        ),
                );
            }
            if !node.entity.todos.is_empty() {
                header_left = header_left.child(
                    el().px((5.0 * s).max(2.0))
                        .py((1.5 * s).max(0.8))
                        .radius((4.0 * s).clamp(2.5, 8.0))
                        .continuous_corners()
                        .fill(with_alpha(pal.todo_coral, 0.18 * detail_alpha))
                        .child(
                            text(format!("!{}", node.entity.todos.len()))
                                .font(ui_tabular_font(
                                    quant_screen_font(10.4 * chip_boost * s),
                                    640.0,
                                ))
                                .color(with_alpha(pal.todo_coral, detail_alpha)),
                        ),
                );
            }

            let mut header_row = row()
                .w_full()
                .items_center()
                .justify_between()
                .gap((5.0 * s).max(2.0))
                .child(header_left);

            let mut right_actions = row().items_center().gap((4.0 * s).max(1.5));
            let mut has_right_action = false;

            if node.entity.source.is_some() {
                has_right_action = true;
                let is_active_code = state.code_preview.is_some()
                    && state.code_context_entity.as_ref() == Some(&node.entity.path);
                let pill_key = if node.is_ghost {
                    format!("ghost-code-pill-{node_idx}-{}", node.entity.path.as_str())
                } else {
                    format!("code-pill-{}", node.entity.path.as_str())
                };
                let code_label = if node.child_count > 0 && cw < 285.0 {
                    "</>"
                } else {
                    "</> Code"
                };
                let code_px = if node.child_count > 0 && cw < 285.0 {
                    5.5
                } else {
                    7.0
                };
                let mut code_pill = tactile_accent_button(
                    pill_key,
                    &pal,
                    accent_color(AccentTone::Emerald),
                    is_active_code,
                )
                .min_h(s_pill_min_h)
                .px((code_px * s).max(2.5))
                .py((2.2 * s).max(1.0))
                .radius(s_pill_rad)
                .opacity(detail_alpha)
                .child(
                    text(code_label)
                        .font(code_mono_font((s_cta_font_sz - 0.25).max(5.5), 580.0))
                        .color(if is_active_code {
                            pal.text_primary
                        } else {
                            accent_badge_text_color(AccentTone::Emerald)
                        }),
                );
                if !node.is_ghost {
                    let code_path = node.entity.path.clone();
                    code_pill = code_pill.on_press(move |s: &mut StageViewState| {
                        s.open_code_for_entity(&code_path);
                    });
                }
                right_actions = right_actions.child(code_pill);
            }

            if node.child_count > 0 {
                has_right_action = true;
                let highlighted_cta =
                    node.is_selected || node.is_hovered || target_glow > 0.25;
                let pill_key = if node.is_ghost {
                    format!("ghost-dive-pill-{node_idx}-{}", node.entity.path.as_str())
                } else {
                    format!("dive-pill-{}", node.entity.path.as_str())
                };
                let mut dive_pill =
                    tactile_accent_button(pill_key, &pal, accent, highlighted_cta)
                        .min_h(s_pill_min_h)
                        .px((7.2 * s).max(3.0))
                        .py((2.2 * s).max(1.0))
                        .radius(s_pill_rad)
                        .opacity(detail_alpha)
                        .child(
                            text("Zoom in ⤵")
                                .font(ui_font(s_cta_font_sz, 600.0))
                                .color(pal.text_primary),
                        );
                if !node.is_ghost {
                    let drill_path = node.entity.path.clone();
                    dive_pill = dive_pill.on_press(move |s: &mut StageViewState| {
                        s.code_preview = None;
                        s.code_context_entity = None;
                        s.sync_layout_insets();
                        s.director
                            .handle_command(DirectorCommand::DrillInto(drill_path.clone()));
                    });
                }
                right_actions = right_actions.child(dive_pill);
            } else if node.entity.source.is_none()
                && snapshot.workspace_purpose == WorkspacePurpose::Build
                && !matches!(node.entity.kind, EntityKind::Actor | EntityKind::ExternalSystem)
            {
                has_right_action = true;
                let pill_key = if node.is_ghost {
                    format!("ghost-spec-pill-{node_idx}-{}", node.entity.path.as_str())
                } else {
                    format!("spec-pill-{}", node.entity.path.as_str())
                };
                let mut spec_pill = tactile_accent_button(
                    pill_key,
                    &pal,
                    accent_color(AccentTone::Amber),
                    false,
                )
                .min_h(s_pill_min_h)
                .px((6.8 * s).max(3.0))
                .py((2.2 * s).max(1.0))
                .radius(s_pill_rad)
                .opacity(detail_alpha)
                .child(
                    text("⚡ Spec")
                        .font(ui_font((s_cta_font_sz - 0.25).max(5.5), 600.0))
                        .color(accent_badge_text_color(AccentTone::Amber)),
                );
                if !node.is_ghost {
                    let spec_path = node.entity.path.clone();
                    spec_pill = spec_pill.on_press(move |s: &mut StageViewState| {
                        s.open_notes_for_entity(&spec_path);
                    });
                }
                right_actions = right_actions.child(spec_pill);
            } else if node.entity.source.is_none()
                && snapshot.workspace_purpose == WorkspacePurpose::Learn
                && node.entity.notes.is_some()
            {
                has_right_action = true;
                let pill_key = if node.is_ghost {
                    format!("ghost-notes-pill-{node_idx}-{}", node.entity.path.as_str())
                } else {
                    format!("notes-pill-{}", node.entity.path.as_str())
                };
                let mut notes_pill = tactile_accent_button(
                    pill_key,
                    &pal,
                    accent_color(AccentTone::Cyan),
                    false,
                )
                .min_h(s_pill_min_h)
                .px((6.8 * s).max(3.0))
                .py((2.2 * s).max(1.0))
                .radius(s_pill_rad)
                .opacity(detail_alpha)
                .child(
                    text("Notes")
                        .font(ui_font((s_cta_font_sz - 0.25).max(5.5), 600.0))
                        .color(accent_badge_text_color(AccentTone::Cyan)),
                );
                if !node.is_ghost {
                    let notes_path = node.entity.path.clone();
                    notes_pill = notes_pill.on_press(move |s: &mut StageViewState| {
                        s.open_notes_for_entity(&notes_path);
                    });
                }
                right_actions = right_actions.child(notes_pill);
            }

            if has_right_action {
                header_row = header_row.child(right_actions);
            }

            card_body = card_body.child(header_row);
        }

        card_body = card_body.child(
            text(node.entity.label.clone())
                .w_full()
                .max_lines(2)
                .font(ui_font(s_title_font_sz, 650.0))
                .color(with_alpha(pal.text_primary, title_alpha)),
        );

        if detail_alpha > 0.04 {
            if let Some(ref tech) = node.entity.tech.as_ref().filter(|t| !t.trim().is_empty()) {
                card_body = card_body.child(
                    row().w_full().items_center().child(
                        el().max_w((card_w - 2.0 * s_px).max(32.0))
                            .px((6.5 * s).max(2.5))
                            .py((2.0 * s).max(1.0))
                            .radius(s_badge_rad)
                            .continuous_corners()
                            .fill(with_alpha(pal.surface_inset, 0.78 * detail_alpha))
                            .border(1.0, with_alpha(pal.hairline_subtle, 0.72 * detail_alpha))
                            .child(
                                text((*tech).clone())
                                    .truncate()
                                    .font(code_mono_font(s_tech_font_sz, 510.0))
                                    .color(with_alpha(badge_ink, 0.94 * detail_alpha)),
                            ),
                    ),
                );
            }

            if desc_reveal > 0.04 && desc_max_lines >= 1 {
                if let Some(ref desc) = node
                    .entity
                    .description
                    .as_ref()
                    .filter(|d| !d.trim().is_empty())
                {
                    let desc_ink = blend_color(pal.text_primary, pal.text_secondary, 0.34, 1.0);
                    card_body = card_body.child(
                        text((*desc).clone())
                            .w_full()
                            .max_lines(desc_max_lines)
                            .font(ui_font(s_desc_font_sz, 450.0))
                            .color(with_alpha(desc_ink, detail_alpha * desc_reveal)),
                    );
                }
            }

            if todo_reveal > 0.04 && !node.entity.todos.is_empty() {
                for todo in node.entity.todos.iter().take(2) {
                    card_body = card_body.child(
                        text(format!("@todo: {todo}"))
                            .w_full()
                            .max_lines(2)
                            .font(code_mono_font(
                                quant_screen_font(10.6 * desc_boost * s),
                                520.0,
                            ))
                            .color(with_alpha(pal.todo_coral, detail_alpha * todo_reveal)),
                    );
                }
            }

            if let Some(badge) = node.runtime_badge.as_ref().filter(|b| !b.trim().is_empty()) {
                let badge_fill_alpha = (0.22 + 0.24 * impact_flash).min(0.48) * detail_alpha;
                let badge_border_alpha = (0.50 + 0.42 * impact_flash).min(0.96) * detail_alpha;
                card_body = card_body.child(
                    row().w_full().items_center().child(
                        el().max_w((card_w - 2.0 * s_px).max(32.0))
                            .px((7.0 * s).max(2.5))
                            .py((2.5 * s).max(1.0))
                            .radius(s_badge_rad)
                            .continuous_corners()
                            .fill(with_alpha(accent, badge_fill_alpha))
                            .border(1.0, with_alpha(accent, badge_border_alpha))
                            .child(
                                text(badge.clone())
                                    .truncate()
                                    .font(code_mono_font(
                                        quant_screen_font(10.6 * chip_boost * s),
                                        590.0,
                                    ))
                                    .color(with_alpha(pal.text_primary, detail_alpha)),
                            ),
                    ),
                );
            }
        }

        world_layer = world_layer.child(card_body);
    }

    if let Some(fx_shape) = build_foreground_fx_shape(&snapshot, (vw, vh)) {
        world_layer = world_layer.child(
            canvas(fx_shape)
                .key("stage-fx-overlay")
                .absolute(0.0, 0.0)
                .size(vw, vh)
                .inert(),
        );
    }

    for lbl in highlighted_edge_labels {
        world_layer = world_layer.child(lbl);
    }

    for (idx, pkt) in snapshot.packets.iter().enumerate() {
        let covered_by_edge = snapshot.edges.iter().any(|e| {
            pkt.from.is_same_or_descendant_of(&e.from) && pkt.to.is_same_or_descendant_of(&e.to)
        });
        if covered_by_edge || pkt.payload.is_empty() || pkt.pill_opacity < 0.04 {
            continue;
        }
        let pill_text = truncate_text(&pkt.payload, 36);
        let font_sz = (12.6 * zoom.sqrt()).clamp(11.0, 14.0);
        let text_w = state
            .director
            .measure_text_width(&pill_text, font_sz, true, true);
        let pill_w = text_w + 26.5;
        let pill_h = (font_sz * 1.34).round() + 8.0;
        let mid = pkt.curve.eval_point(0.5);
        let mid_x = mid.x * zoom + pan.x;
        let mid_y = mid.y * zoom + pan.y;
        if mid_x < -96.0 || mid_x > vw + 96.0 || mid_y < -48.0 || mid_y > vh + 48.0 {
            continue;
        }
        let px = (mid_x - pill_w * 0.5).clamp(10.0, (vw - pill_w - 10.0).max(10.0));
        let py = (mid_y - pill_h - 10.0).max(TOP_BAR_HEIGHT + 8.0);
        world_layer = world_layer.child(
            row()
                .key(format!("pkt-orphan-callout-{idx}"))
                .absolute(px, py)
                .inert()
                .items_center()
                .gap(5.5)
                .px(7.5)
                .py(3.5)
                .radius(RADIUS_BADGE + 1.5)
                .continuous_corners()
                .fill(blend_color(
                    pal.surface_elevated,
                    pal.edge_highlight,
                    0.12,
                    0.96 * pkt.pill_opacity,
                ))
                .border(1.25, with_alpha(pal.edge_highlight, 0.85 * pkt.pill_opacity))
                .shadow(4.0, 12.0, with_alpha(pal.shadow_ambient, pkt.pill_opacity))
                .child(
                    el().size(5.5, 5.5)
                        .radius(3.0)
                        .fill(with_alpha(pal.packet_core, pkt.pill_opacity)),
                )
                .child(
                    text(pill_text)
                        .font(code_mono_font(font_sz, 600.0))
                        .color(with_alpha(pal.text_primary, pkt.pill_opacity)),
                ),
        );
    }

    if snapshot.nodes.is_empty() {
        let empty_w = (vw - 48.0).clamp(240.0, 380.0);
        world_layer = world_layer.child(
            frosted_hud_panel(
                col()
                    .key("empty-scope-card")
                    .absolute(
                        ((vw - empty_w) * 0.5).max(16.0),
                        ((vh - 110.0) * 0.5).max(TOP_BAR_HEIGHT + 24.0),
                    )
                    .w(empty_w)
                    .padding(16.0)
                    .gap(6.0),
                &pal,
                RADIUS_CARD,
            )
            .inert()
            .child(
                text("No C4 entities in this scope")
                    .font(ui_font(13.5, 620.0))
                    .color(pal.text_primary),
            )
            .child(
                text("Add system, container, or component declarations in your .c4stage file.")
                    .w_full()
                    .font(ui_font(11.4, 440.0))
                    .color(pal.text_secondary),
            ),
        );
    }

    let mut root = el()
        .key("stage-root")
        .w_full()
        .h_full()
        .fill(pal.canvas_bg)
        .on_layout(|s: &mut StageViewState, r| {
            let next = (r[2], r[3]);
            if next.0 > 1.0
                && next.1 > 1.0
                && ((s.viewport.0 - next.0).abs() > 0.5 || (s.viewport.1 - next.1).abs() > 0.5)
            {
                s.viewport = next;
                s.director.set_viewport(next.0, next.1);
                s.sync_layout_insets();
            }
        })
        .child(world_layer)
        .child(render_altitude_top_spotlight(&snapshot, vw))
        .child(
            el().key("hud-topbar-layer")
                .absolute(0.0, 0.0)
                .w(vw)
                .child(render_top_bar(state, &snapshot, vw)),
        );

    let left_pane_w = if state.code_preview.is_some() && vw >= 760.0 {
        (vw - state.code_sidebar_width(vw) - 20.0).max(240.0)
    } else {
        vw
    };

    if snapshot.transition_banner_alpha > 0.02
        && let Some((ref tag, ref label)) = snapshot.transition_banner
    {
        let banner_alpha = snapshot.transition_banner_alpha.clamp(0.0, 1.0);
        let cue_tone = if snapshot.transition_banner_is_ascend
            || tag.contains("Diving")
            || tag.contains("Inside")
        {
            active_altitude_tone
        } else if label.contains("Entering") {
            AccentTone::Cyan
        } else {
            AccentTone::Emerald
        };
        let cue_accent = accent_color(cue_tone);
        let banner_max_w = (left_pane_w - 32.0).max(180.0);
        let est_w = (state.director.measure_text_width(tag, 10.6, true, false)
            + state.director.measure_text_width(label, 11.8, true, false)
            + 56.0)
            .clamp(180.0, banner_max_w);
        let px = ((left_pane_w - est_w) * 0.5).max(12.0);
        let arrival_pill = frosted_glass_surface(
            row()
                .key("step-transition-arrival-pill")
                .absolute(px, TOP_BAR_HEIGHT + 14.0)
                .max_w(banner_max_w)
                .px(11.0)
                .py(6.0)
                .items_center()
                .gap(8.0),
            &pal,
            RADIUS_ISLAND,
        )
        .inert()
        .opacity(banner_alpha)
        .border(1.2, with_alpha(cue_accent, 0.62))
        .shadow(0.0, 16.0, with_alpha(cue_accent, 0.24))
        .child(
            el().px(7.0)
                .py(2.0)
                .radius(RADIUS_BADGE)
                .fill(with_alpha(cue_accent, 0.20))
                .border(1.0, with_alpha(cue_accent, 0.45))
                .child(
                    text(tag.clone())
                        .font(ui_font(10.6, 650.0))
                        .color(accent_badge_text_color(cue_tone)),
                ),
        )
        .child(
            text(label.clone())
                .max_w((banner_max_w - 110.0).max(96.0))
                .truncate()
                .font(ui_font(11.8, 600.0))
                .color(pal.text_primary),
        );
        root = root.child(arrival_pill);
    }

    let has_visible_selected = snapshot.selected_node.as_ref().is_some_and(|sel| {
        snapshot
            .nodes
            .iter()
            .any(|n| !n.is_ghost && &n.entity.path == sel)
    });
    let is_compact_explore = !snapshot.flow_active && !has_visible_selected;
    let dock_w = (left_pane_w - 24.0).clamp(240.0, 1080.0);
    let dock_x = if is_compact_explore {
        16.0
    } else {
        ((left_pane_w - dock_w) * 0.5).max(12.0)
    };
    let dock_h = compute_bottom_dock_height(state, &snapshot);
    let dock_y = (vh - dock_h).max(TOP_BAR_HEIGHT + 18.0);
    if is_compact_explore {
        root = root.child(
            el().key("hud-explore-launcher-layer")
                .pin(Some(16.0), None, None, Some(12.0))
                .on_wheel(|s: &mut StageViewState, w, _| apply_canvas_wheel_zoom(s, w))
                .on_magnify(|s: &mut StageViewState, m, _| apply_canvas_magnify_zoom(s, m))
                .child(render_explore_launcher_pill(state, &snapshot)),
        );
    } else {
        root = root.child(
            el().key("hud-bottom-dock-layer")
                .pin(Some(dock_x), None, None, Some(12.0))
                .w(dock_w)
                .on_wheel(|s: &mut StageViewState, w, _| apply_canvas_wheel_zoom(s, w))
                .on_magnify(|s: &mut StageViewState, m, _| apply_canvas_magnify_zoom(s, m))
                .child(render_bottom_dock(state, &snapshot, dock_w)),
        );
    }

    if let Some(ref banner) = state.status_banner {
        root = root.child(
            frosted_hud_panel(
                row()
                    .key("status-banner")
                    .absolute(14.0, (dock_y - 42.0).max(TOP_BAR_HEIGHT + 10.0))
                    .max_w((vw - 28.0).max(200.0))
                    .items_center()
                    .gap(8.0)
                    .px(11.0)
                    .py(5.5)
                    .cursor(rune::Cursor::Pointer)
                    .on_press(|s: &mut StageViewState| s.clear_banner()),
                &pal,
                RADIUS_CONTROL + 2.0,
            )
            .border(1.0, with_alpha(accent_color(AccentTone::Amber), 0.55))
            .transition(
                Transition::offset(0.0, 6.0)
                    .combined(Transition::scale(0.97))
                    .combined(Transition::opacity()),
            )
            .transition_motion(
                Curve::tween(0.16, Easing::EASE_OUT),
                Curve::tween(0.11, Easing::EASE_OUT),
            )
            .child(
                text(banner.clone())
                    .shrink()
                    .min_w(0.0)
                    .truncate()
                    .font(ui_font(11.0, 530.0))
                    .color(accent_badge_text_color(AccentTone::Amber)),
            )
            .child(
                text("✕")
                    .font(ui_font(10.5, 560.0))
                    .color(pal.text_muted),
            ),
        );
    }

    if state.show_flows_popover && !snapshot.available_flows.is_empty() {
        let modal_w = (vw - 32.0).clamp(300.0, 560.0);
        let active_flow_id = snapshot.narrative.as_ref().map(|n| n.flow_id.as_str());
        let popover = render_flows_popover(
            &snapshot.available_flows,
            active_flow_id,
            state.flows_cursor,
            modal_w,
        );
        let est_h = (snapshot.available_flows.len() as f32 * 40.0 + 82.0).min(vh - TOP_BAR_HEIGHT - 90.0);
        let px = dock_x;
        let py = (dock_y - est_h - 10.0).max(TOP_BAR_HEIGHT + 12.0);
        root = root
            .child(
                el().key("hud-flows-scrim")
                    .absolute(0.0, 0.0)
                    .size(vw, vh)
                    .fill(with_alpha(pal.scrim_backdrop, 0.35))
                    .on_press(|s: &mut StageViewState| {
                        s.show_flows_popover = false;
                    }),
            )
            .child(
                el().key("hud-flows-popover-layer")
                    .absolute(px, py)
                    .child(popover),
            );
    }

    if state.show_theme_picker {
        let modal_w = (vw - 44.0).clamp(320.0, 560.0);
        let picker = render_theme_picker(state.theme, state.theme_cursor, modal_w);
        let rows: f32 = if modal_w < 460.0 { 10.0 } else { 5.0 };
        let est_h = (rows * 59.0 + 108.0).min(vh - TOP_BAR_HEIGHT - 32.0);
        let dx = ((vw - modal_w) * 0.5).max(16.0);
        let dy = ((vh - est_h) * 0.5).max(TOP_BAR_HEIGHT + 12.0);
        root = root
            .child(
                el().key("hud-theme-scrim")
                    .absolute(0.0, 0.0)
                    .size(vw, vh)
                    .fill(pal.scrim_backdrop)
                    .transition(Transition::opacity())
                    .transition_motion(
                        Curve::tween(0.16, Easing::EASE_OUT),
                        Curve::tween(0.11, Easing::EASE_OUT),
                    )
                    .on_press(|s: &mut StageViewState| {
                        s.cancel_theme_picker();
                    }),
            )
            .child(
                el().key("hud-theme-picker-layer")
                    .absolute(dx, dy)
                    .child(picker),
            );
    }

    if state.show_catalog_drawer {
        let modal_w = (vw - 44.0).clamp(320.0, 660.0);
        let max_body_h = (vh - 240.0).clamp(180.0, 490.0);
        let drawer = render_catalog_drawer(
            &state.catalog,
            state.catalog_tab,
            &state.catalog_filter,
            state.catalog_cursor,
            modal_w,
            max_body_h,
        );
        let filtered_count = state
            .catalog
            .filtered_requests(state.catalog_tab, &state.catalog_filter)
            .len()
            .max(1);
        let est_drawer_h = (filtered_count as f32 * 52.0 + 210.0).min(max_body_h + 178.0);
        let dx = ((vw - modal_w) * 0.5).max(16.0);
        let dy = ((vh - est_drawer_h) * 0.5).max(TOP_BAR_HEIGHT + 12.0);
        root = root
            .child(
                el().key("hud-catalog-scrim")
                    .absolute(0.0, 0.0)
                    .size(vw, vh)
                    .fill(pal.scrim_backdrop)
                    .transition(Transition::opacity())
                    .transition_motion(
                        Curve::tween(0.16, Easing::EASE_OUT),
                        Curve::tween(0.11, Easing::EASE_OUT),
                    )
                    .on_press(|s: &mut StageViewState| {
                        s.show_catalog_drawer = false;
                        s.catalog_filter.clear();
                    }),
            )
            .child(
                el().key("hud-catalog-drawer-layer")
                    .absolute(dx, dy)
                    .child(drawer),
            );
    }

    if state.show_notes_drawer {
        let note = resolve_active_notes(&snapshot);
        let modal_w = (vw - 44.0).clamp(320.0, 680.0);
        let max_body_h = (vh - 200.0).clamp(180.0, 520.0);
        let drawer = render_notes_drawer(&note, modal_w, max_body_h);
        let est_lines = note.body.lines().count().clamp(6, 22);
        let est_drawer_h = (est_lines as f32 * 24.0 + 118.0).min(max_body_h + 110.0);
        let dx = ((vw - modal_w) * 0.5).max(16.0);
        let dy = ((vh - est_drawer_h) * 0.5).max(TOP_BAR_HEIGHT + 12.0);
        root = root
            .child(
                el().key("hud-notes-scrim")
                    .absolute(0.0, 0.0)
                    .size(vw, vh)
                    .fill(pal.scrim_backdrop)
                    .transition(Transition::opacity())
                    .transition_motion(
                        Curve::tween(0.16, Easing::EASE_OUT),
                        Curve::tween(0.11, Easing::EASE_OUT),
                    )
                    .on_press(|s: &mut StageViewState| {
                        s.show_notes_drawer = false;
                    }),
            )
            .child(
                el().key("hud-notes-drawer-layer")
                    .absolute(dx, dy)
                    .child(drawer),
            );
    }

    if let Some(ref preview) = state.code_preview {
        let (panel_x, panel_y, panel_w, panel_h) = state.docked_code_panel_geometry(vw, vh);
        let arch = state.build_code_architecture_context(&snapshot);
        let live_step_sync = state.code_follow_flow && snapshot.flow_active;
        let drawer = render_code_drawer(
            preview,
            &arch,
            live_step_sync,
            panel_w,
            panel_h,
            |s: &mut StageViewState| {
                s.code_preview = None;
                s.code_context_entity = None;
                s.code_follow_flow = false;
                s.sync_layout_insets();
            },
            |s: &mut StageViewState| s.trigger_open_selected_in_editor(),
            |s: &mut StageViewState, target: EntityPath| s.jump_code_sidebar_to_entity(target),
        );
        root = root.child(
            el().key("hud-code-drawer-layer")
                .absolute(panel_x, panel_y)
                .child(drawer),
        );
    }

    root
}

pub fn render_snapshot_to_rgba(
    mut state: StageViewState,
    width: u32,
    height: u32,
    scale: f32,
) -> Result<Vec<u8>, String> {
    let safe_w = width.max(1);
    let safe_h = height.max(1);
    let safe_scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let logical = (safe_w as f32 / safe_scale, safe_h as f32 / safe_scale);
    state.viewport = logical;
    state.director.set_viewport(logical.0, logical.1);
    if state.director.snapshot().portal_phase != c4_portal_choreography::PortalTransitionPhase::Idle
    {
        state.sync_layout_insets();
    } else {
        let insets = state.desired_insets();
        state.director.snap_insets(insets);
    }

    set_active_theme(state.theme);
    let system_dark = !state.theme.is_light();
    let mut rt = rune::Runtime::new(
        state,
        render_stage_view,
        logical,
        rune::Env {
            system_dark,
            scale: safe_scale,
        },
    );
    rt.add_font(c4_layout::ROBOTO_REGULAR);
    rt.add_font(c4_layout::ROBOTO_BOLD);
    rt.add_font(c4_layout::FIRA_CODE_REGULAR);
    rt.set_font_families("Roboto", "Fira Code");
    rt.frame(0.0);

    let gpu = rune::Gpu::headless();
    let target =
        rune::render::Offscreen::new(&gpu.device, safe_w, safe_h).with_readback(&gpu.device);
    let mut renderer = rune::render::Renderer::new(&gpu.device, rune::render::OFFSCREEN_FORMAT);
    renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
    Ok(target.read(&gpu.device))
}

#[allow(clippy::too_many_arguments)]
pub fn render_live_portal_snapshot_to_rgba(
    workspace: C4WorkspaceModel,
    workspace_root: PathBuf,
    target_scope: EntityPath,
    ascend: bool,
    elapsed_s: f64,
    width: u32,
    height: u32,
    scale: f32,
) -> Result<Vec<u8>, String> {
    let safe_w = width.max(1);
    let safe_h = height.max(1);
    let safe_scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let logical = (safe_w as f32 / safe_scale, safe_h as f32 / safe_scale);
    let state = StageViewState::new(workspace, workspace_root, logical);
    set_active_theme(state.theme);
    let system_dark = !state.theme.is_light();
    let mut rt = rune::Runtime::new(
        state,
        render_stage_view,
        logical,
        rune::Env {
            system_dark,
            scale: safe_scale,
        },
    );
    rt.add_font(c4_layout::ROBOTO_REGULAR);
    rt.add_font(c4_layout::ROBOTO_BOLD);
    rt.add_font(c4_layout::FIRA_CODE_REGULAR);
    rt.set_font_families("Roboto", "Fira Code");
    rt.frame(0.0);

    if ascend {
        rt.state
            .director
            .handle_command(DirectorCommand::DrillInto(target_scope));
        for _ in 0..45 {
            rt.state.director.advance_clock(1.0 / 60.0);
            rt.state.sync_layout_insets();
            rt.invalidate();
            rt.frame(1.0 / 60.0);
        }
        rt.state.director.handle_command(DirectorCommand::AscendOne);
    } else {
        rt.state
            .director
            .handle_command(DirectorCommand::DrillInto(target_scope));
    }

    let ticks = (elapsed_s * 60.0).round().max(1.0) as usize;
    for _ in 0..ticks {
        rt.state.director.advance_clock(1.0 / 60.0);
        rt.state.sync_layout_insets();
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }

    let gpu = rune::Gpu::headless();
    let target =
        rune::render::Offscreen::new(&gpu.device, safe_w, safe_h).with_readback(&gpu.device);
    let mut renderer = rune::render::Renderer::new(&gpu.device, rune::render::OFFSCREEN_FORMAT);
    renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
    Ok(target.read(&gpu.device))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordChoreographyMode {
    FlowWalkthrough,
    PortalTour,
}

#[allow(clippy::too_many_arguments)]
pub fn render_recorded_showcase_frames(
    mut state: StageViewState,
    mode: RecordChoreographyMode,
    width: u32,
    height: u32,
    fps: u32,
    max_steps: usize,
) -> Result<Vec<Vec<u8>>, String> {
    let safe_w = width.max(1);
    let safe_h = height.max(1);
    let safe_fps = fps.clamp(8, 30);
    let logical = (safe_w as f32, safe_h as f32);
    state.viewport = logical;
    state.director.set_viewport(logical.0, logical.1);
    let insets = state.desired_insets();
    state.director.snap_insets(insets);

    set_active_theme(state.theme);
    let system_dark = !state.theme.is_light();
    let mut rt = rune::Runtime::new(
        state,
        render_stage_view,
        logical,
        rune::Env {
            system_dark,
            scale: 1.0,
        },
    );
    rt.add_font(c4_layout::ROBOTO_REGULAR);
    rt.add_font(c4_layout::ROBOTO_BOLD);
    rt.add_font(c4_layout::FIRA_CODE_REGULAR);
    rt.set_font_families("Roboto", "Fira Code");
    rt.frame(0.0);

    let gpu = rune::Gpu::headless();
    let target =
        rune::render::Offscreen::new(&gpu.device, safe_w, safe_h).with_readback(&gpu.device);
    let mut renderer = rune::render::Renderer::new(&gpu.device, rune::render::OFFSCREEN_FORMAT);

    let mut frames: Vec<Vec<u8>> = Vec::new();
    let dt = 1.0 / safe_fps as f64;
    let capture_for = |rt: &mut rune::Runtime<StageViewState>,
                       renderer: &mut rune::render::Renderer,
                       frames: &mut Vec<Vec<u8>>,
                       seconds: f64| {
        let ticks = ((seconds * safe_fps as f64).round() as usize).max(1);
        for _ in 0..ticks {
            rt.state.sync_layout_insets();
            rt.state.director.advance_clock(dt);
            rt.invalidate();
            rt.frame(dt);
            renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, rt);
            frames.push(target.read(&gpu.device));
        }
    };

    match mode {
        RecordChoreographyMode::FlowWalkthrough => {
            capture_for(&mut rt, &mut renderer, &mut frames, 0.85);
            let total_steps = rt
                .state
                .director
                .workspace()
                .flows()
                .first()
                .map(|f| f.steps.len())
                .unwrap_or(0);
            if total_steps > 0 {
                rt.state
                    .director
                    .handle_command(DirectorCommand::StartFlow(0));
                rt.state.sync_layout_insets();
                capture_for(&mut rt, &mut renderer, &mut frames, 2.0);
                let step_limit = total_steps.min(max_steps.max(1));
                for _ in 1..step_limit {
                    rt.state
                        .director
                        .handle_command(DirectorCommand::StepNext);
                    rt.state.sync_layout_insets();
                    capture_for(&mut rt, &mut renderer, &mut frames, 2.3);
                }
            }
            if rt.state.director.workspace().purpose == WorkspacePurpose::Learn
                || rt.state.director.workspace().notes.is_some()
            {
                rt.state.toggle_notes_drawer();
                capture_for(&mut rt, &mut renderer, &mut frames, 1.45);
            }
        }
        RecordChoreographyMode::PortalTour => {
            capture_for(&mut rt, &mut renderer, &mut frames, 0.85);
            let c1_target = rt
                .state
                .director
                .workspace()
                .children_of(None)
                .into_iter()
                .find(|e| rt.state.director.workspace().has_children(&e.path))
                .map(|e| e.path.clone());
            if let Some(c1) = c1_target {
                rt.state.handle_node_click(c1.clone());
                capture_for(&mut rt, &mut renderer, &mut frames, 0.55);
                rt.state
                    .director
                    .handle_command(DirectorCommand::DrillInto(c1.clone()));
                capture_for(&mut rt, &mut renderer, &mut frames, 1.45);

                let c2_target = rt
                    .state
                    .director
                    .workspace()
                    .children_of(Some(&c1))
                    .into_iter()
                    .find(|e| rt.state.director.workspace().has_children(&e.path))
                    .map(|e| e.path.clone());
                if let Some(c2) = c2_target {
                    rt.state
                        .director
                        .handle_command(DirectorCommand::DrillInto(c2.clone()));
                    capture_for(&mut rt, &mut renderer, &mut frames, 1.45);

                    let code_target = rt
                        .state
                        .director
                        .workspace()
                        .children_of(Some(&c2))
                        .into_iter()
                        .find(|e| e.source.is_some())
                        .map(|e| e.path.clone());
                    if let Some(code_ep) = code_target {
                        rt.state.open_code_for_entity(&code_ep);
                        capture_for(&mut rt, &mut renderer, &mut frames, 1.35);
                        rt.state.code_preview = None;
                    }
                }
                rt.state
                    .director
                    .handle_command(DirectorCommand::AscendTo(None));
                capture_for(&mut rt, &mut renderer, &mut frames, 1.25);
            }
        }
    }

    Ok(frames)
}

#[cfg(test)]
mod tests {
    use c4_model::{C4Entity, CanonicalRelationship, EntityKind, EntityLevel};

    use super::*;

    #[test]
    fn linear_decoded_obsidian_palette_avoids_srgb_gamma_washout() {
        let pal = palette();
        assert!(
            pal.canvas_bg.r < 0.005 && pal.canvas_bg.g < 0.006 && pal.canvas_bg.b < 0.009,
            "expected linear-decoded obsidian (< 0.01 linear), got {:?}",
            pal.canvas_bg
        );
        assert!(pal.surface.b > pal.canvas_bg.b);
        assert!(pal.surface_elevated.b > pal.surface.b);
    }

    #[test]
    fn selecting_unoccluded_node_keeps_camera_stationary() {
        let mut ws = C4WorkspaceModel::new("NoShift");
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("api").unwrap(),
            "Checkout API",
            EntityLevel::Root,
            EntityKind::Service,
        ));
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("db").unwrap(),
            "Ledger DB",
            EntityLevel::Root,
            EntityKind::Database,
        ));
        ws.add_relationship(CanonicalRelationship {
            id: "e1".into(),
            from: EntityPath::parse("api").unwrap(),
            to: EntityPath::parse("db").unwrap(),
            label: "Append".into(),
            protocol: Some("SQL".into()),
        });

        let mut state = StageViewState::new(ws, PathBuf::from("."), (1280.0, 800.0));
        let before_insets = state.desired_insets();
        let before_pose = state.director.camera_pose();

        state.handle_node_click(EntityPath::parse("api").unwrap());
        state.sync_layout_insets();
        for _ in 0..20 {
            state.director.advance_clock(1.0 / 60.0);
        }

        let after_insets = state.desired_insets();
        let after_pose = state.director.camera_pose();
        assert_eq!(before_insets, after_insets);
        assert!((before_pose.zoom - after_pose.zoom).abs() < 1e-4);
        assert!((before_pose.pan.x - after_pose.pan.x).abs() < 1e-3);
        assert!((before_pose.pan.y - after_pose.pan.y).abs() < 1e-3);
    }

    #[test]
    fn stress_mode_toggle_swaps_and_restores_original_workspace() {
        let mut ws = C4WorkspaceModel::new("Original Workspace");
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("svc").unwrap(),
            "Core Service",
            EntityLevel::Root,
            EntityKind::Service,
        ));

        let mut state = StageViewState::new(ws, PathBuf::from("."), (1280.0, 800.0));
        assert!(!state.stress_mode_active);
        assert_eq!(state.director.workspace().title, "Original Workspace");

        state.toggle_stress_mode();
        assert!(state.stress_mode_active);
        assert!(state.director.workspace().flows().len() >= 6);

        state.toggle_stress_mode();
        assert!(!state.stress_mode_active);
        assert_eq!(state.director.workspace().title, "Original Workspace");
    }

    #[test]
    fn pinch_and_trackpad_wheel_over_c4_card_zoom_immediately_around_cursor() {
        let mut ws = C4WorkspaceModel::new("PinchOverCard");
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("payments").unwrap(),
            "Payments Platform",
            EntityLevel::Root,
            EntityKind::SoftwareSystem,
        ));
        let state = StageViewState::new(ws, PathBuf::from("."), (1280.0, 800.0));
        let mut rt = rune::Runtime::new(
            state,
            render_stage_view,
            (1280.0, 800.0),
            rune::Env {
                system_dark: true,
                scale: 2.0,
            },
        );
        rt.add_font(c4_layout::ROBOTO_REGULAR);
        rt.add_font(c4_layout::ROBOTO_BOLD);
        rt.add_font(c4_layout::FIRA_CODE_REGULAR);
        rt.frame(0.0);

        let snap = rt.state.director.snapshot();
        let card = &snap.nodes[0];
        let cx = (card.world_rect.x + card.world_rect.width * 0.5) * snap.camera_zoom
            + snap.camera_pan.x;
        let cy = (card.world_rect.y + card.world_rect.height * 0.5) * snap.camera_zoom
            + snap.camera_pan.y;
        let before_zoom = rt.state.director.camera_pose().zoom;

        rt.pointer_move(cx, cy);
        rt.magnify_event(
            rune::MagnifyEvent::new(0.0)
                .at(cx, cy)
                .phase(rune::GesturePhase::Began),
        );
        rt.magnify_event(
            rune::MagnifyEvent::new(0.25)
                .at(cx, cy)
                .phase(rune::GesturePhase::Moved),
        );
        rt.magnify_event(
            rune::MagnifyEvent::new(0.0)
                .at(cx, cy)
                .phase(rune::GesturePhase::Ended),
        );
        rt.frame(1.0 / 120.0);

        let after_pinch_zoom = rt.state.director.camera_pose().zoom;
        assert!(
            after_pinch_zoom > before_zoom * 1.20,
            "expected immediate 1:1 pinch zoom over card, before={before_zoom}, after={after_pinch_zoom}"
        );

        rt.wheel_event(
            rune::WheelEvent::new(0.0, -32.0)
                .at(cx, cy)
                .precise(true)
                .phase(rune::GesturePhase::Moved),
        );
        rt.frame(1.0 / 120.0);
        let after_trackpad_zoom_out = rt.state.director.camera_pose().zoom;
        assert!(
            after_trackpad_zoom_out < after_pinch_zoom,
            "expected smooth trackpad scroll over card to zoom out immediately"
        );
    }

    #[test]
    fn dragging_over_c4_card_pans_canvas_without_selecting_and_code_drawer_blocks_scrim_dismiss() {
        let mut ws = C4WorkspaceModel::new("InteractionGuard");
        let mut card_entity = C4Entity::new(
            EntityPath::parse("payments").unwrap(),
            "Payments Platform",
            EntityLevel::Root,
            EntityKind::SoftwareSystem,
        );
        card_entity.source = c4_model::SourceLocation::parse("Cargo.toml:1..8");
        ws.upsert_entity(card_entity);

        let state = StageViewState::new(ws, PathBuf::from("."), (1280.0, 800.0));
        let mut rt = rune::Runtime::new(
            state,
            render_stage_view,
            (1280.0, 800.0),
            rune::Env {
                system_dark: true,
                scale: 2.0,
            },
        );
        rt.add_font(c4_layout::ROBOTO_REGULAR);
        rt.add_font(c4_layout::ROBOTO_BOLD);
        rt.add_font(c4_layout::FIRA_CODE_REGULAR);
        rt.set_font_families("Roboto", "Fira Code");
        rt.frame(0.0);

        let snap = rt.state.director.snapshot();
        let card = &snap.nodes[0];
        let cx = (card.world_rect.x + card.world_rect.width * 0.5) * snap.camera_zoom
            + snap.camera_pan.x;
        let cy = (card.world_rect.y + card.world_rect.height * 0.5) * snap.camera_zoom
            + snap.camera_pan.y;
        let pan_before = rt.state.director.camera_pose().pan;

        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_move(cx + 42.0, cy + 18.0);
        rt.pointer_up(cx + 42.0, cy + 18.0);
        rt.frame(1.0 / 60.0);

        let pan_after = rt.state.director.camera_pose().pan;
        assert!(
            (pan_after.x - (pan_before.x + 42.0)).abs() < 2.0,
            "expected dragging across card to pan stage by +42px, before={:?}, after={:?}",
            pan_before,
            pan_after
        );
        assert!(
            rt.state.director.snapshot().selected_node.is_none(),
            "pan-dragging across a card must not fire card selection click"
        );

        rt.state
            .open_code_for_entity(&EntityPath::parse("payments").unwrap());
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.state.code_preview.is_some());

        rt.pointer_move(640.0, 400.0);
        rt.pointer_down(640.0, 400.0);
        rt.pointer_up(640.0, 400.0);
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.code_preview.is_some(),
            "clicking inside code drawer body must not leak through to backdrop scrim"
        );
    }

    #[test]
    fn deep_dive_notes_and_two_tab_catalog_filter_work_without_shifting_camera() {
        use crate::catalog_drawer::{
            StageCatalogEntry, StageCatalogModel, StageCatalogSection, StageDeckKind,
        };

        let mut ws = C4WorkspaceModel::new("Visioner Learn");
        ws.purpose = WorkspacePurpose::Learn;
        ws.notes = Some("## Workspace Mental Model\nHigh-level framing.".to_string());
        let mut api = C4Entity::new(
            EntityPath::parse("api").unwrap(),
            "Checkout API",
            EntityLevel::Root,
            EntityKind::Service,
        );
        api.notes = Some("## Under the Hood\nIdempotent handler.".to_string());
        ws.upsert_entity(api);

        let mut state = StageViewState::new(ws, PathBuf::from("."), (1280.0, 800.0));
        let before_insets = state.desired_insets();
        state.handle_node_click(EntityPath::parse("api").unwrap());
        let after_insets = state.desired_insets();
        assert_eq!(before_insets, after_insets);

        let snap = state.director.snapshot();
        let resolved = resolve_active_notes(&snap);
        assert!(resolved.has_explicit_notes);
        assert!(resolved.body.contains("Idempotent handler"));

        let mk_entry = |name: &str, title: &str| StageCatalogEntry {
            path: PathBuf::from(format!("/tmp/{name}")),
            title: title.to_string(),
            file_name: name.to_string(),
            flow_count: 1,
            is_active: false,
            badge: None,
        };
        state.catalog = StageCatalogModel {
            active_deck_badge: None,
            active_deck_accent: None,
            sections: vec![
                StageCatalogSection {
                    deck: StageDeckKind::CurrentSession,
                    title: "Current Session".to_string(),
                    short_label: "Session".to_string(),
                    accent: AccentTone::Emerald,
                    is_builtin_library: false,
                    entries: vec![mk_entry("client_c4.vision", "Client Payments C4")],
                },
                StageCatalogSection {
                    deck: StageDeckKind::Collection("OAuth 2.0 & Identity".to_string()),
                    title: "OAuth 2.0 & Identity".to_string(),
                    short_label: "OAuth".to_string(),
                    accent: AccentTone::Cyan,
                    is_builtin_library: true,
                    entries: vec![mk_entry("oauth2_pkce.c4stage", "OAuth 2.1 PKCE")],
                },
            ],
        };

        assert_eq!(state.catalog.filtered_requests(0, "").len(), 1);
        assert_eq!(
            state.catalog.filtered_requests(0, "")[0].path,
            PathBuf::from("/tmp/client_c4.vision")
        );
        assert_eq!(state.catalog.filtered_requests(1, "").len(), 1);
        assert_eq!(
            state.catalog.filtered_requests(1, "")[0].path,
            PathBuf::from("/tmp/oauth2_pkce.c4stage")
        );
        assert_eq!(state.catalog.filtered_requests(0, "pkce").len(), 1);
        assert_eq!(
            state.catalog.filtered_requests(0, "pkce")[0].path,
            PathBuf::from("/tmp/oauth2_pkce.c4stage")
        );
    }

    #[test]
    fn bounded_source_resolver_blocks_absolute_and_parent_traversal_paths() {
        use std::path::Path;
        assert!(resolve_bounded_source_path(Path::new("."), "Cargo.toml").is_ok());
        assert!(resolve_bounded_source_path(Path::new("/tmp"), "/etc/passwd").is_err());
        assert!(resolve_bounded_source_path(Path::new("/tmp"), "../../etc/passwd").is_err());
        assert!(resolve_bounded_source_path(Path::new("."), "-rf").is_err());
    }

    #[test]
    fn terminal_hover_settles_in_single_frame_while_native_window_keeps_smooth_tween() {
        let mut ws = C4WorkspaceModel::new("HoverMotion");
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("api").unwrap(),
            "Checkout API",
            EntityLevel::Root,
            EntityKind::Service,
        ));

        let terminal_state = StageViewState::new(ws.clone(), PathBuf::from("."), (1280.0, 800.0));
        let mut terminal_rt = rune::Runtime::new(
            terminal_state,
            render_stage_view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        terminal_rt.add_font(c4_layout::ROBOTO_REGULAR);
        terminal_rt.add_font(c4_layout::ROBOTO_BOLD);
        terminal_rt.add_font(c4_layout::FIRA_CODE_REGULAR);
        terminal_rt.set_font_families("Roboto", "Fira Code");
        terminal_rt.frame(0.0);

        let (card_x, card_y) = terminal_rt.find("node-api").expect("node-api rect");
        terminal_rt.pointer_move(card_x, card_y);
        assert!(
            !terminal_rt.frame(1.0 / 60.0),
            "terminal hover on C4 card should settle in one frame without tween backlog"
        );
        assert_eq!(
            terminal_rt.state.director.hovered_node().map(|p| p.as_str()),
            Some("api")
        );

        let (btn_x, btn_y) = terminal_rt
            .find("btn-notes-drawer")
            .expect("btn-notes-drawer rect");
        terminal_rt.pointer_move(btn_x, btn_y);
        assert!(
            !terminal_rt.frame(1.0 / 60.0),
            "terminal hover on HUD button should settle in one frame without tween backlog"
        );
        assert!(terminal_rt.state.director.hovered_node().is_none());

        let mut native_state = StageViewState::new(ws, PathBuf::from("."), (1280.0, 800.0));
        native_state.is_native_window = true;
        let mut native_rt = rune::Runtime::new(
            native_state,
            render_stage_view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        native_rt.add_font(c4_layout::ROBOTO_REGULAR);
        native_rt.add_font(c4_layout::ROBOTO_BOLD);
        native_rt.add_font(c4_layout::FIRA_CODE_REGULAR);
        native_rt.set_font_families("Roboto", "Fira Code");
        native_rt.frame(0.0);

        let (native_btn_x, native_btn_y) = native_rt
            .find("btn-notes-drawer")
            .expect("native btn-notes-drawer rect");
        native_rt.pointer_move(native_btn_x, native_btn_y);
        assert!(
            native_rt.frame(1.0 / 60.0),
            "native window mode should keep smooth multi-frame hover tween"
        );
    }

    #[test]
    fn live_code_panel_syncs_with_flow_step_sources_without_blocking_navigation() {
        use c4_model::{FlowDefinition, FlowOperation, FlowStep, SourceLocation};

        let mut ws = C4WorkspaceModel::new("StepCodeSync");
        let mut api = C4Entity::new(
            EntityPath::parse("api").unwrap(),
            "Auth API",
            EntityLevel::Root,
            EntityKind::Service,
        );
        api.source = Some(SourceLocation::parse("Cargo.toml:1..10").unwrap());
        ws.upsert_entity(api);

        let mut step1 = FlowStep::new("1. Explicit step source");
        step1.source = Some(SourceLocation::parse("Cargo.toml:2..6").unwrap());
        step1.operations.push(FlowOperation::Focus {
            targets: vec![EntityPath::parse("api").unwrap()],
        });

        let mut step2 = FlowStep::new("2. Fallback entity source");
        step2.operations.push(FlowOperation::MutateNode {
            target: EntityPath::parse("api").unwrap(),
            badge: Some("VERIFIED".to_string()),
            accent: Some(AccentTone::Emerald),
        });

        ws.add_flow(FlowDefinition {
            id: "sync_flow".to_string(),
            title: "Sync Flow".to_string(),
            steps: vec![step1, step2],
        });

        let mut state = StageViewState::new(ws, PathBuf::from("."), (1280.0, 800.0));
        state.director.handle_command(DirectorCommand::StartFlow(0));
        state.open_live_step_code();

        assert!(state.code_preview.is_some());
        assert!(state.code_follow_flow);
        assert!(
            !state.is_any_modal_open(),
            "docked live code panel must not block flow stepping shortcuts"
        );
        assert_eq!(
            state
                .code_preview
                .as_ref()
                .map(|p| p.location.display_compact()),
            Some("Cargo.toml:2..6".to_string())
        );
        assert!(
            state.desired_insets().right > 300.0,
            "wide viewport should reserve right inset for docked live code panel"
        );

        state.director.handle_command(DirectorCommand::StepNext);
        state.sync_layout_insets();
        assert_eq!(
            state
                .code_preview
                .as_ref()
                .map(|p| p.location.display_compact()),
            Some("Cargo.toml:1..10".to_string())
        );
    }

    #[test]
    fn wheel_zoom_out_over_selected_inspector_and_backspace_with_docked_code_ascend_cleanly() {
        let mut ws = C4WorkspaceModel::new("SelectedZoomOut");
        let payments = EntityPath::parse("payments").unwrap();
        let payments_api = EntityPath::parse("payments.api").unwrap();
        ws.upsert_entity(C4Entity::new(
            payments.clone(),
            "Payments Platform",
            EntityLevel::Root,
            EntityKind::SoftwareSystem,
        ));
        let mut api = C4Entity::new(
            payments_api.clone(),
            "Checkout API",
            EntityLevel::Container,
            EntityKind::Service,
        );
        api.source = c4_model::SourceLocation::parse("Cargo.toml:1..8");
        ws.upsert_entity(api);

        let state = StageViewState::new(ws, PathBuf::from("."), (1280.0, 800.0));
        let mut rt = rune::Runtime::new(
            state,
            render_stage_view,
            (1280.0, 800.0),
            rune::Env {
                system_dark: true,
                scale: 2.0,
            },
        );
        rt.add_font(c4_layout::ROBOTO_REGULAR);
        rt.add_font(c4_layout::ROBOTO_BOLD);
        rt.add_font(c4_layout::FIRA_CODE_REGULAR);
        rt.set_font_families("Roboto", "Fira Code");
        rt.frame(0.0);

        rt.state
            .director
            .handle_command(DirectorCommand::DrillInto(payments.clone()));
        for _ in 0..60 {
            rt.state.director.advance_clock(1.0 / 60.0);
        }
        rt.state.handle_node_click(payments_api.clone());
        rt.invalidate();
        rt.frame(1.0 / 60.0);

        assert_eq!(rt.state.director.active_scope(), Some(&payments));
        let (insp_x, insp_y) = rt
            .find("hud-entity-inspector")
            .expect("selected entity inspector rect");
        rt.pointer_move(insp_x, insp_y);

        for _ in 0..16 {
            rt.wheel_event(
                rune::WheelEvent::new(0.0, -42.0)
                    .at(insp_x, insp_y)
                    .precise(true)
                    .phase(rune::GesturePhase::Moved),
            );
            rt.state.director.advance_clock(1.0 / 60.0);
            rt.frame(1.0 / 60.0);
        }
        rt.wheel_event(
            rune::WheelEvent::new(0.0, 6.0)
                .at(insp_x, insp_y)
                .precise(true)
                .phase(rune::GesturePhase::Moved),
        );
        for _ in 0..45 {
            rt.state.director.advance_clock(1.0 / 60.0);
            rt.frame(1.0 / 60.0);
        }
        assert!(
            rt.state.director.active_scope().is_none(),
            "wheel zoom-out over selected inspector must ascend cleanly to root"
        );

        rt.state
            .director
            .handle_command(DirectorCommand::DrillInto(payments.clone()));
        for _ in 0..60 {
            rt.state.director.advance_clock(1.0 / 60.0);
        }
        rt.state.handle_node_click(payments_api.clone());
        rt.state.open_code_for_entity(&payments_api);
        assert!(rt.state.code_preview.is_some());

        rt.state.handle_backspace_key();
        assert!(
            rt.state.director.active_scope().is_none(),
            "backspace inside nested scope must ascend even with docked code panel open"
        );
        assert!(
            rt.state.code_preview.is_none(),
            "ascending out of scope should dismiss stale entity code preview"
        );
    }

    #[test]
    fn center_altitude_track_and_lit_boundary_reflect_c1_to_c4_without_edge_fog_or_idle_frames() {
        let mut ws = C4WorkspaceModel::new("AltitudeTrack");
        let c1 = EntityPath::parse("sys").unwrap();
        let c2 = EntityPath::parse("sys.api").unwrap();
        let c3 = EntityPath::parse("sys.api.auth").unwrap();
        let c4 = EntityPath::parse("sys.api.auth.verify").unwrap();

        ws.upsert_entity(C4Entity::new(
            c1.clone(),
            "Core System",
            EntityLevel::Root,
            EntityKind::SoftwareSystem,
        ));
        ws.upsert_entity(C4Entity::new(
            c2.clone(),
            "API Container",
            EntityLevel::Container,
            EntityKind::Service,
        ));
        ws.upsert_entity(C4Entity::new(
            c3.clone(),
            "Auth Component",
            EntityLevel::Component,
            EntityKind::Component,
        ));
        ws.upsert_entity(C4Entity::new(
            c4,
            "verifyToken()",
            EntityLevel::Component,
            EntityKind::Concept,
        ));

        let state = StageViewState::new(ws, PathBuf::from("."), (1280.0, 800.0));
        let mut rt = rune::Runtime::new(
            state,
            render_stage_view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.add_font(c4_layout::ROBOTO_REGULAR);
        rt.add_font(c4_layout::ROBOTO_BOLD);
        rt.add_font(c4_layout::FIRA_CODE_REGULAR);
        rt.set_font_families("Roboto", "Fira Code");
        rt.frame(0.0);

        let verify_clean_settled = |rt: &mut rune::Runtime<StageViewState>, expect_boundary: bool| {
            rt.invalidate();
            let animating = rt.frame(1.0 / 60.0);
            assert!(
                !animating,
                "settled terminal altitude track and boundary glow must not trigger idle frames"
            );
            let full_viewport_fog = rt.instances().iter().any(|inst| {
                inst.rect[0].abs() < 1.0
                    && inst.rect[1].abs() < 1.0
                    && (inst.rect[2] - 1280.0).abs() < 1.0
                    && (inst.rect[3] - 800.0).abs() < 1.0
                    && inst.params[2] >= 8.0
                    && inst.fill[3] > 0.01
            });
            assert!(
                !full_viewport_fog,
                "must not paint full-viewport 4-edge inset fog"
            );
            let (track_x, _) = rt
                .find("hud-center-altitude-track")
                .expect("centered 4-level altitude track");
            assert!(
                (track_x - 640.0).abs() < 48.0,
                "altitude track should remain centered in top bar, got x={track_x}"
            );
            for step_idx in 0..4 {
                assert!(
                    rt.find(&format!("altitude-step-{step_idx}")).is_some(),
                    "missing altitude-step-{step_idx}"
                );
            }
            if expect_boundary {
                assert!(rt.find("scope-boundary-glow").is_some());
                assert!(rt.find("boundary-legend").is_some());
            } else {
                assert!(rt.find("scope-boundary-glow").is_none());
            }
        };

        verify_clean_settled(&mut rt, false);
        for target in [c1, c2, c3] {
            rt.state
                .director
                .handle_command(DirectorCommand::DrillInto(target));
            for _ in 0..140 {
                rt.state.director.advance_clock(1.0 / 60.0);
            }
            verify_clean_settled(&mut rt, true);
        }

        let (c1_x, c1_y) = rt
            .find("altitude-step-0")
            .expect("clickable C1 Context step in altitude track");
        rt.pointer_move(c1_x, c1_y);
        rt.pointer_down(c1_x, c1_y);
        rt.pointer_up(c1_x, c1_y);
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.director.active_scope().is_none(),
            "clicking C1 Context in top-center altitude track should ascend directly to root"
        );
    }

    #[test]
    fn architecture_code_sidebar_loads_full_file_and_hops_between_caller_and_callee_code() {
        let mut ws = C4WorkspaceModel::new("CodeCallChain");
        let verifier = EntityPath::parse("verifier").unwrap();
        let signer = EntityPath::parse("signer").unwrap();
        let vault = EntityPath::parse("vault").unwrap();

        let mut e_ver = C4Entity::new(
            verifier.clone(),
            "PKCE Verifier",
            EntityLevel::Root,
            EntityKind::Component,
        );
        e_ver.source = c4_model::SourceLocation::parse("Cargo.toml:1..5");
        let mut e_sig = C4Entity::new(
            signer.clone(),
            "Token Minter",
            EntityLevel::Root,
            EntityKind::Component,
        );
        e_sig.description = Some("Signs short-lived tokens and rotates refresh families".into());
        e_sig.source = c4_model::SourceLocation::parse("src/components.rs:195..205");
        let mut e_vault = C4Entity::new(
            vault.clone(),
            "Token Vault",
            EntityLevel::Root,
            EntityKind::Database,
        );
        e_vault.source = c4_model::SourceLocation::parse("Cargo.toml:2..8");

        ws.upsert_entity(e_ver);
        ws.upsert_entity(e_sig);
        ws.upsert_entity(e_vault);
        ws.add_relationship(CanonicalRelationship {
            id: "r1".into(),
            from: verifier.clone(),
            to: signer.clone(),
            label: "PKCE verified".into(),
            protocol: None,
        });
        ws.add_relationship(CanonicalRelationship {
            id: "r2".into(),
            from: signer.clone(),
            to: vault.clone(),
            label: "Issue JWT + RT".into(),
            protocol: Some("JSON".into()),
        });

        let state = StageViewState::new(ws, PathBuf::from("."), (1280.0, 800.0));
        let mut rt = rune::Runtime::new(
            state,
            render_stage_view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.add_font(c4_layout::ROBOTO_REGULAR);
        rt.add_font(c4_layout::ROBOTO_BOLD);
        rt.add_font(c4_layout::FIRA_CODE_REGULAR);
        rt.set_font_families("Roboto", "Fira Code");
        rt.frame(0.0);

        rt.state.open_code_for_entity(&signer);
        rt.invalidate();
        let animating = rt.frame(1.0 / 60.0);
        assert!(
            !animating,
            "opening full-height code sidebar in terminal mode must settle cleanly"
        );
        assert_eq!(rt.state.director.snapshot().selected_node, Some(signer.clone()));
        let preview = rt.state.code_preview.as_ref().expect("loaded code preview");
        assert_eq!(preview.window_start_line, 1);
        assert_eq!(preview.focus_line_number, 200);
        let (_, focus_line_y) = rt
            .find("code-line-200")
            .expect("focused code line must be mounted");
        assert!(
            (80.0..790.0).contains(&focus_line_y),
            "focused code line 200 must auto-scroll into the visible code viewport, got y={focus_line_y}"
        );

        let arch = rt
            .state
            .build_code_architecture_context(&rt.state.director.snapshot());
        assert_eq!(arch.callers.len(), 1);
        assert_eq!(arch.callers[0].peer_path, verifier);
        assert!(arch.callers[0].has_code);
        assert_eq!(arch.callees.len(), 1);
        assert_eq!(arch.callees[0].peer_path, vault);
        assert!(arch.callees[0].has_code);

        let (hop_x, hop_y) = rt
            .find("code-hop-in-0")
            .expect("clickable inbound caller hop chip");
        rt.pointer_move(hop_x, hop_y);
        rt.pointer_down(hop_x, hop_y);
        rt.pointer_up(hop_x, hop_y);
        rt.frame(1.0 / 60.0);

        assert_eq!(
            rt.state.director.snapshot().selected_node,
            Some(verifier),
            "clicking inbound caller chip must select caller on C4 canvas"
        );
        assert_eq!(
            rt.state
                .code_preview
                .as_ref()
                .map(|p| p.location.display_compact()),
            Some("Cargo.toml:1..5".to_string()),
            "clicking inbound caller chip must jump code sidebar to caller source"
        );
    }

    #[test]
    fn clicking_code_icon_across_two_blocks_replaces_sidebar_instead_of_closing() {
        let mut ws = C4WorkspaceModel::new("TwoBlockCodeSwitch");
        let pkce_check = EntityPath::parse("pkce_check").unwrap();
        let pkce_child = EntityPath::parse("pkce_check.consume_grant").unwrap();
        let signer = EntityPath::parse("signer").unwrap();

        let mut e_pkce = C4Entity::new(
            pkce_check.clone(),
            "PKCE & Grant Verifier",
            EntityLevel::Root,
            EntityKind::Component,
        );
        e_pkce.source = c4_model::SourceLocation::parse("Cargo.toml:1..6");

        let e_child = C4Entity::new(
            pkce_child,
            "consumeSingleUseAuthGrant(code)",
            EntityLevel::Container,
            EntityKind::Component,
        );

        let mut e_signer = C4Entity::new(
            signer.clone(),
            "Token & Refresh Minter",
            EntityLevel::Root,
            EntityKind::Component,
        );
        e_signer.source = c4_model::SourceLocation::parse("src/components.rs:195..205");

        ws.upsert_entity(e_pkce);
        ws.upsert_entity(e_child);
        ws.upsert_entity(e_signer);

        let state = StageViewState::new(ws, PathBuf::from("."), (1440.0, 860.0));
        let mut rt = rune::Runtime::new(
            state,
            render_stage_view,
            (1440.0, 860.0),
            rune::Env::new(true, 1.0),
        );
        rt.add_font(c4_layout::ROBOTO_REGULAR);
        rt.add_font(c4_layout::ROBOTO_BOLD);
        rt.add_font(c4_layout::FIRA_CODE_REGULAR);
        rt.set_font_families("Roboto", "Fira Code");
        rt.frame(0.0);

        let (sig_x, sig_y) = rt
            .find("code-pill-signer")
            .expect("leaf block with source must render </> Code pill");
        assert!(
            rt.find("code-pill-pkce_check").is_some(),
            "container block with source must also render </> Code pill alongside Zoom in"
        );

        rt.pointer_move(sig_x, sig_y);
        rt.pointer_down(sig_x, sig_y);
        rt.pointer_up(sig_x, sig_y);
        rt.frame(1.0 / 60.0);
        for _ in 0..45 {
            rt.state.director.advance_clock(1.0 / 60.0);
            rt.invalidate();
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.code_context_entity, Some(signer.clone()));
        assert_eq!(
            rt.state
                .code_preview
                .as_ref()
                .map(|p| p.location.display_compact()),
            Some("src/components.rs:195..205".to_string())
        );

        let (pkce_x, pkce_y) = rt
            .find("code-pill-pkce_check")
            .expect("second block </> Code pill must remain clickable while sidebar is open");
        rt.pointer_move(pkce_x, pkce_y);
        rt.pointer_down(pkce_x, pkce_y);
        rt.pointer_up(pkce_x, pkce_y);
        rt.frame(1.0 / 60.0);

        assert!(
            rt.state.code_preview.is_some(),
            "clicking </> Code icon on second block must replace open code sidebar instead of closing it"
        );
        assert_eq!(rt.state.code_context_entity, Some(pkce_check.clone()));
        assert_eq!(
            rt.state
                .code_preview
                .as_ref()
                .map(|p| p.location.display_compact()),
            Some("Cargo.toml:1..6".to_string())
        );

        rt.state.handle_node_click(signer.clone());
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.code_context_entity,
            Some(pkce_check),
            "selecting second block card must not prematurely hijack code_context_entity"
        );

        let (insp_x, insp_y) = rt
            .find("inspector-code-btn")
            .expect("bottom inspector </> View Code button for selected second block");
        rt.pointer_move(insp_x, insp_y);
        rt.pointer_down(insp_x, insp_y);
        rt.pointer_up(insp_x, insp_y);
        rt.frame(1.0 / 60.0);

        assert!(
            rt.state.code_preview.is_some(),
            "clicking bottom inspector </> View Code for a different block must replace sidebar instead of closing"
        );
        assert_eq!(rt.state.code_context_entity, Some(signer));
        assert_eq!(
            rt.state
                .code_preview
                .as_ref()
                .map(|p| p.location.display_compact()),
            Some("src/components.rs:195..205".to_string())
        );
    }

    #[test]
    fn zooming_cards_stays_unscaled_and_settles_immediately_without_blur_tail() {
        let mut ws = C4WorkspaceModel::new("ZoomSharpness");
        let auth = EntityPath::parse("auth").unwrap();
        let auth_child = EntityPath::parse("auth.token").unwrap();
        let leaf = EntityPath::parse("leaf").unwrap();

        let e_auth = C4Entity::new(
            auth.clone(),
            "Authorization Server",
            EntityLevel::Root,
            EntityKind::SoftwareSystem,
        );
        let e_child = C4Entity::new(
            auth_child,
            "Token Service",
            EntityLevel::Container,
            EntityKind::Service,
        );
        let mut e_leaf = C4Entity::new(
            leaf.clone(),
            "Token Minter",
            EntityLevel::Root,
            EntityKind::Component,
        );
        e_leaf.source = c4_model::SourceLocation::parse("Cargo.toml:1..5");

        ws.upsert_entity(e_auth);
        ws.upsert_entity(e_child);
        ws.upsert_entity(e_leaf);

        let state = StageViewState::new(ws, PathBuf::from("."), (1440.0, 860.0));
        let mut rt = rune::Runtime::new(
            state,
            render_stage_view,
            (1440.0, 860.0),
            rune::Env::new(true, 2.0),
        );
        rt.add_font(c4_layout::ROBOTO_REGULAR);
        rt.add_font(c4_layout::ROBOTO_BOLD);
        rt.add_font(c4_layout::FIRA_CODE_REGULAR);
        rt.set_font_families("Roboto", "Fira Code");
        rt.frame(0.0);
        let _ = rt.instances();

        let center = Point::new(720.0, 430.0);
        for factor in [0.88_f32, 0.88, 0.88, 1.18, 1.18, 1.18, 1.18] {
            rt.state
                .director
                .handle_command(DirectorCommand::ZoomImmediateAround {
                    factor,
                    cursor_screen: center,
                });
            rt.invalidate();
            let animating = rt.frame(1.0 / 60.0);
            let _ = rt.instances();
            assert!(
                !animating && !rt.animating(),
                "screen-space card layout must not trigger Rune ScaleMotion::Moving settle delay"
            );
            assert!(rt.find("dive-pill-auth").is_some());
            assert!(rt.find("code-pill-leaf").is_some());
        }
    }
}
