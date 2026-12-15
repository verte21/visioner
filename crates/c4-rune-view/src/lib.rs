pub mod canvas_shapes;
pub mod code_drawer;
pub mod hud;
pub mod theme;

use std::path::PathBuf;
use std::time::Instant;

use c4_layout::Point;
use c4_model::{AccentTone, C4WorkspaceModel, EntityPath};
use c4_portal_choreography::{DirectorCommand, StageDirector};
use rune::{Cx, El, canvas, col, el, row, text};

use crate::canvas_shapes::build_scene_canvas_shape;
use crate::code_drawer::{LoadedCodePreview, load_code_preview, render_code_drawer};
use crate::hud::{render_explain_and_inspector_card, render_flow_scrubber, render_top_bar};
use crate::theme::{PALETTE, accent_color, entity_accent, ui_font, with_alpha};

pub struct StageViewState {
    pub director: StageDirector,
    pub workspace_root: PathBuf,
    pub viewport: (f32, f32),
    pub show_explain_card: bool,
    pub code_preview: Option<LoadedCodePreview>,
    pub last_click: Option<(EntityPath, Instant)>,
    pub dragging_canvas: bool,
    pub last_drag_point: Option<Point>,
    pub request_native_toggle: bool,
    pub request_open_editor: Option<String>,
    pub request_prev_history: bool,
    pub request_next_history: bool,
    pub request_quit: bool,
    pub status_banner: Option<String>,
    pub mermaid_source: Option<String>,
}

impl StageViewState {
    pub fn new(workspace: C4WorkspaceModel, workspace_root: PathBuf, viewport: (f32, f32)) -> Self {
        Self {
            director: StageDirector::new(workspace, viewport),
            workspace_root,
            viewport,
            show_explain_card: true,
            code_preview: None,
            last_click: None,
            dragging_canvas: false,
            last_drag_point: None,
            request_native_toggle: false,
            request_open_editor: None,
            request_prev_history: false,
            request_next_history: false,
            request_quit: false,
            status_banner: None,
            mermaid_source: None,
        }
    }

    pub fn open_code_for_entity(&mut self, path: &EntityPath) {
        if let Some(entity) = self.director.workspace().entity(path) {
            if let Some(ref src) = entity.source {
                self.code_preview = Some(load_code_preview(&self.workspace_root, src));
            }
        }
    }

    pub fn handle_node_click(&mut self, path: EntityPath) {
        let now = Instant::now();
        let is_double_click = self
            .last_click
            .as_ref()
            .map(|(prev_path, prev_t)| {
                prev_path == &path && now.duration_since(*prev_t).as_millis() < 340
            })
            .unwrap_or(false);
        self.last_click = Some((path.clone(), now));

        if is_double_click {
            if self.director.workspace().has_children(&path) {
                self.code_preview = None;
                self.director
                    .handle_command(DirectorCommand::DrillInto(path));
            } else {
                self.open_code_for_entity(&path);
            }
        } else {
            self.director
                .handle_command(DirectorCommand::SelectNode(Some(path)));
        }
    }

    pub fn handle_enter_key(&mut self) {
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

    pub fn handle_backspace_key(&mut self) {
        if self.code_preview.is_some() {
            self.code_preview = None;
        } else {
            self.director.handle_command(DirectorCommand::AscendOne);
        }
    }

    pub fn trigger_open_selected_in_editor(&mut self) {
        if let Some(ref preview) = self.code_preview {
            self.request_open_editor = Some(format!(
                "{}:{}",
                preview.resolved_path, preview.location.start_line
            ));
            return;
        }
        if let Some(selected) = self.director.snapshot().selected_node {
            if let Some(entity) = self.director.workspace().entity(&selected) {
                if let Some(ref src) = entity.source {
                    let full = self.workspace_root.join(&src.path);
                    self.request_open_editor = Some(format!("{}:{}", full.display(), src.start_line));
                }
            }
        }
    }
}

pub fn render_stage_view(state: &StageViewState, _cx: &mut Cx<StageViewState>) -> El {
    let snapshot = state.director.snapshot();
    let (vw, vh) = state.viewport;
    let zoom = snapshot.camera_zoom.max(0.1);
    let pan = snapshot.camera_pan;

    let bg_shape = build_scene_canvas_shape(&snapshot, (vw, vh));
    let mut root = el()
        .key("stage-root")
        .w_full()
        .h_full()
        .fill(PALETTE.canvas_bg)
        .child(
            canvas(bg_shape)
                .key("stage-canvas")
                .absolute(0.0, 0.0)
                .size(vw, vh)
                .on_wheel(|s: &mut StageViewState, w, _| {
                    let factor: f32 = if w.dy < 0.0 {
                        1.12
                    } else if w.dy > 0.0 {
                        0.89
                    } else {
                        1.0
                    };
                    if (factor - 1.0).abs() > 0.001 {
                        let cursor = Point::new(s.viewport.0 * 0.5, s.viewport.1 * 0.5);
                        s.director.handle_command(DirectorCommand::ZoomAround {
                            factor,
                            cursor_screen: cursor,
                        });
                    }
                    true
                })
                .on_magnify(|s: &mut StageViewState, m, _| {
                    let factor = (1.0 + m.delta).clamp(0.75, 1.35);
                    let cursor = Point::new(s.viewport.0 * 0.5, s.viewport.1 * 0.5);
                    s.director.handle_command(DirectorCommand::ZoomAround {
                        factor,
                        cursor_screen: cursor,
                    });
                    true
                })
                .on_drag(|s: &mut StageViewState, d: &mut rune::Drag, _| {
                    let cur = Point::new(d.x, d.y);
                    if let Some(prev) = s.last_drag_point {
                        s.director.handle_command(DirectorCommand::PanBy {
                            dx: cur.x - prev.x,
                            dy: cur.y - prev.y,
                        });
                    }
                    if !matches!(d.phase, rune::Phase::Down | rune::Phase::Move) {
                        s.last_drag_point = None;
                    } else {
                        s.last_drag_point = Some(cur);
                    }
                }),
        );

    if let Some(ref boundary) = snapshot.boundary {
        let bx = boundary.world_rect.x * zoom + pan.x + 14.0;
        let by = boundary.world_rect.y * zoom + pan.y + 10.0;
        root = root.child(
            el().key("boundary-legend")
                .absolute(bx, by)
                .child(
                    text(format!("{} (Boundary)", boundary.label))
                        .font(ui_font((12.5 * zoom).clamp(10.0, 18.0), 560.0))
                        .color(accent_color(AccentTone::Blue)),
                ),
        );
    }

    for (idx, edge) in snapshot.edges.iter().enumerate() {
        if edge.label.is_empty() && edge.aggregated_call_count <= 1 {
            continue;
        }
        let lx = edge.label_anchor.x * zoom + pan.x - 42.0;
        let ly = edge.label_anchor.y * zoom + pan.y - 10.0;
        let label_text = if edge.aggregated_call_count > 1 {
            format!("{} (+{})", edge.label, edge.aggregated_call_count)
        } else if let Some(ref proto) = edge.protocol {
            format!("{} [{}]", edge.label, proto)
        } else {
            edge.label.clone()
        };
        root = root.child(
            el().key(format!("edge-lbl-{idx}"))
                .absolute(lx, ly)
                .px(6.0)
                .py(2.0)
                .radius(5.0)
                .fill(with_alpha(PALETTE.canvas_bg, 0.88 * edge.opacity))
                .child(
                    text(label_text)
                        .font(ui_font((10.5 * zoom).clamp(9.0, 14.0), 460.0))
                        .color(if edge.highlighted {
                            PALETTE.edge_highlight
                        } else {
                            with_alpha(PALETTE.text_secondary, edge.opacity)
                        }),
                ),
        );
    }

    for node in &snapshot.nodes {
        let accent = entity_accent(node.entity.kind, node.runtime_accent);
        let cx_pos = (node.world_rect.x + node.world_rect.width * 0.5) * zoom + pan.x;
        let cy_pos = (node.world_rect.y + node.world_rect.height * 0.5) * zoom + pan.y;
        let sw = node.world_rect.width * zoom * node.scale;
        let sh = node.world_rect.height * zoom * node.scale;
        let sx = cx_pos - sw * 0.5;
        let sy = cy_pos - sh * 0.5;

        let click_path = node.entity.path.clone();
        let hover_path = node.entity.path.clone();

        let mut header_row = row().w_full().gap(6.0).child(
            text(node.entity.kind.badge_label())
                .font(ui_font((9.5 * zoom).clamp(8.5, 13.0), 560.0))
                .color(with_alpha(accent, node.opacity)),
        );
        if node.child_count > 0 {
            header_row = header_row.child(
                text(format!("⤵ {}", node.child_count))
                    .font(ui_font((9.5 * zoom).clamp(8.5, 13.0), 500.0))
                    .color(with_alpha(PALETTE.text_muted, node.opacity)),
            );
        } else if node.entity.source.is_some() {
            header_row = header_row.child(
                text("</>")
                    .font(ui_font((9.5 * zoom).clamp(8.5, 13.0), 540.0))
                    .color(with_alpha(accent_color(AccentTone::Emerald), node.opacity)),
            );
        }
        if !node.entity.todos.is_empty() {
            header_row = header_row.child(
                text(format!("!{}", node.entity.todos.len()))
                    .font(ui_font((9.5 * zoom).clamp(8.5, 13.0), 600.0))
                    .color(PALETTE.todo_coral),
            );
        }

        let mut card_body = col()
            .key(format!("node-{}", node.entity.path.as_str()))
            .absolute(sx, sy)
            .size(sw, sh)
            .px((12.0 * zoom).clamp(6.0, 16.0))
            .py((10.0 * zoom).clamp(5.0, 14.0))
            .gap(3.0)
            .on_press(move |s: &mut StageViewState| {
                s.handle_node_click(click_path.clone());
            })
            .on_hover_change(move |s: &mut StageViewState, entered, _| {
                if entered {
                    s.director
                        .handle_command(DirectorCommand::HoverNode(Some(hover_path.clone())));
                } else if s.director.snapshot().hovered_node.as_ref() == Some(&hover_path) {
                    s.director.handle_command(DirectorCommand::HoverNode(None));
                }
            })
            .child(header_row)
            .child(
                text(node.entity.label.clone())
                    .font(ui_font((14.0 * zoom).clamp(10.0, 20.0), 600.0))
                    .color(with_alpha(PALETTE.text_primary, node.opacity)),
            );

        if let Some(ref tech) = node.entity.tech {
            card_body = card_body.child(
                text(tech.clone())
                    .font(ui_font((10.5 * zoom).clamp(8.5, 14.0), 460.0))
                    .color(with_alpha(PALETTE.text_secondary, node.opacity)),
            );
        }
        if let Some(ref badge) = node.runtime_badge {
            card_body = card_body.child(
                el().px(6.0)
                    .py(2.0)
                    .radius(4.0)
                    .fill(with_alpha(accent, 0.25 * node.opacity))
                    .child(
                        text(badge.clone())
                            .font(ui_font((10.0 * zoom).clamp(8.5, 13.5), 540.0))
                            .color(with_alpha(PALETTE.text_primary, node.opacity)),
                    ),
            );
        }

        root = root.child(card_body);
    }

    for (idx, pkt) in snapshot.packets.iter().enumerate() {
        if pkt.payload.is_empty() {
            continue;
        }
        let px = pkt.position.x * zoom + pan.x + 12.0;
        let py = pkt.position.y * zoom + pan.y - 22.0;
        root = root.child(
            el().key(format!("pkt-pill-{idx}"))
                .absolute(px, py)
                .px(7.0)
                .py(3.0)
                .radius(6.0)
                .fill(with_alpha(accent_color(AccentTone::Cyan), 0.90))
                .child(
                    text(pkt.payload.clone())
                        .font(ui_font(10.5, 600.0))
                        .color(PALETTE.canvas_bg),
                ),
        );
    }

    root = root.child(
        el().absolute(0.0, 0.0)
            .w(vw)
            .child(render_top_bar(state, &snapshot)),
    );

    if let Some(card) = render_explain_and_inspector_card(state, &snapshot) {
        let card_x = (vw - 360.0).max(16.0);
        root = root.child(el().absolute(card_x, 54.0).child(card));
    }

    if let Some(ref preview) = state.code_preview {
        let drawer = render_code_drawer(
            preview,
            |s: &mut StageViewState| s.code_preview = None,
            |s: &mut StageViewState| s.trigger_open_selected_in_editor(),
        );
        let dx = ((vw - 560.0) * 0.5).max(16.0);
        let dy = ((vh - 360.0) * 0.5).max(60.0);
        root = root.child(el().absolute(dx, dy).child(drawer));
    }

    if let Some(scrubber) = render_flow_scrubber(&snapshot) {
        let sx = ((vw - 520.0) * 0.5).max(16.0);
        let sy = (vh - 54.0).max(64.0);
        root = root.child(el().absolute(sx, sy).child(scrubber));
    }

    if let Some(ref banner) = state.status_banner {
        root = root.child(
            el().key("status-banner")
                .absolute(16.0, (vh - 92.0).max(60.0))
                .px(10.0)
                .py(5.0)
                .radius(6.0)
                .fill(with_alpha(accent_color(AccentTone::Amber), 0.25))
                .child(
                    text(banner.clone())
                        .font(ui_font(11.0, 500.0))
                        .color(PALETTE.text_primary),
                ),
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
    let logical = (width as f32 / scale, height as f32 / scale);
    state.viewport = logical;
    state.director.set_viewport(logical.0, logical.1);

    let mut rt = rune::Runtime::new(
        state,
        render_stage_view,
        logical,
        rune::Env {
            system_dark: true,
            scale,
        },
    );
    rt.frame(0.0);

    let gpu = rune::Gpu::headless();
    let target =
        rune::render::Offscreen::new(&gpu.device, width, height).with_readback(&gpu.device);
    let mut renderer = rune::render::Renderer::new(&gpu.device, rune::render::OFFSCREEN_FORMAT);
    renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
    Ok(target.read(&gpu.device))
}
