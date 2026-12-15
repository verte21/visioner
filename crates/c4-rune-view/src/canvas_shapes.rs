use c4_layout::Point;
use c4_model::EntityKind;
use c4_portal_choreography::RenderSceneSnapshot;
use rune::{Color, LineCap, Path, Shape};

use crate::theme::{PALETTE, entity_accent, with_alpha};

pub fn build_scene_canvas_shape(snapshot: &RenderSceneSnapshot, viewport: (f32, f32)) -> Shape {
    let (vw, vh) = (viewport.0.max(1.0), viewport.1.max(1.0));
    let zoom = snapshot.camera_zoom.max(0.1);
    let pan = snapshot.camera_pan;

    let to_screen = |pt: Point| -> [f32; 2] { [pt.x * zoom + pan.x, pt.y * zoom + pan.y] };

    let mut shape = Shape::new();

    let step = (44.0 * zoom).clamp(24.0, 96.0);
    let start_x = pan.x.rem_euclid(step);
    let start_y = pan.y.rem_euclid(step);
    let mut gx = start_x;
    while gx < vw {
        let mut gy = start_y;
        while gy < vh {
            shape = shape.line([gx, gy], [gx + 1.5, gy], 1.5, LineCap::Round, PALETTE.grid_dot);
            gy += step;
        }
        gx += step;
    }

    if let Some(ref boundary) = snapshot.boundary {
        let bx = boundary.world_rect.x * zoom + pan.x;
        let by = boundary.world_rect.y * zoom + pan.y;
        let bw = boundary.world_rect.width * zoom;
        let bh = boundary.world_rect.height * zoom;

        let rect_path = rounded_rect_path(bx, by, bw, bh, 16.0 * zoom.clamp(0.7, 1.4));
        shape = shape.fill_path(
            &rect_path,
            Color {
                r: 0.14,
                g: 0.24,
                b: 0.42,
                a: boundary.fill_alpha.clamp(0.04, 0.22),
            },
        );
        shape = draw_dashed_rect(shape, bx, by, bw, bh, 10.0, 7.0, 1.5, PALETTE.border_strong);
    }

    for edge in &snapshot.edges {
        let p0 = to_screen(edge.curve.p0);
        let p1 = to_screen(edge.curve.p1);
        let p2 = to_screen(edge.curve.p2);
        let p3 = to_screen(edge.curve.p3);
        let stroke_color = if edge.highlighted {
            with_alpha(PALETTE.edge_highlight, edge.opacity)
        } else {
            with_alpha(PALETTE.edge_default, edge.opacity)
        };
        let stroke_w = if edge.highlighted { 2.6 } else { 1.7 };
        let path = Path::new().move_to(p0).cubic_to(p1, p2, p3);
        shape = shape.stroke_path(&path, stroke_w, LineCap::Round, stroke_color);

        let tan = edge.curve.eval_tangent(0.98);
        let arrow_len = (9.5 * zoom.clamp(0.75, 1.35)).max(7.0);
        let arrow_w = arrow_len * 0.52;
        let tip = p3;
        let base = [tip[0] - tan.x * arrow_len, tip[1] - tan.y * arrow_len];
        let perp = [-tan.y, tan.x];
        let left = [base[0] + perp[0] * arrow_w, base[1] + perp[1] * arrow_w];
        let right = [base[0] - perp[0] * arrow_w, base[1] - perp[1] * arrow_w];
        let head = Path::new()
            .move_to(tip)
            .line_to(left)
            .line_to(right)
            .close();
        shape = shape.fill_path(&head, stroke_color);
    }

    for node in &snapshot.nodes {
        let accent = entity_accent(node.entity.kind, node.runtime_accent);
        let cx = (node.world_rect.x + node.world_rect.width * 0.5) * zoom + pan.x;
        let cy = (node.world_rect.y + node.world_rect.height * 0.5) * zoom + pan.y;
        let sw = node.world_rect.width * zoom * node.scale;
        let sh = node.world_rect.height * zoom * node.scale;
        let sx = cx - sw * 0.5;
        let sy = cy - sh * 0.5;

        if node.arrival_pulse > 0.01 {
            let glow_pad = 6.0 + 10.0 * node.arrival_pulse;
            let glow_path = rounded_rect_path(
                sx - glow_pad,
                sy - glow_pad,
                sw + glow_pad * 2.0,
                sh + glow_pad * 2.0,
                16.0,
            );
            shape = shape.stroke_path(
                &glow_path,
                3.0,
                LineCap::Round,
                with_alpha(accent, (1.0 - node.arrival_pulse) * 0.75),
            );
        }

        let silhouette = match node.entity.kind {
            EntityKind::Database | EntityKind::Storage => {
                let cap_h = (12.0 * zoom).clamp(8.0, 16.0);
                let body = rounded_rect_path(sx, sy + cap_h * 0.4, sw, sh - cap_h * 0.4, 12.0);
                shape = shape.fill_path(&body, with_alpha(PALETTE.surface, node.opacity));
                let cap = Path::new()
                    .move_to([sx + 4.0, sy + cap_h])
                    .cubic_to(
                        [sx + sw * 0.25, sy],
                        [sx + sw * 0.75, sy],
                        [sx + sw - 4.0, sy + cap_h],
                    )
                    .cubic_to(
                        [sx + sw * 0.75, sy + cap_h * 1.9],
                        [sx + sw * 0.25, sy + cap_h * 1.9],
                        [sx + 4.0, sy + cap_h],
                    )
                    .close();
                shape = shape.fill_path(&cap, with_alpha(accent, 0.28 * node.opacity));
                body
            }
            EntityKind::State => rounded_rect_path(sx, sy, sw, sh, (sh * 0.42).min(28.0)),
            EntityKind::Queue | EntityKind::Buffer => rounded_rect_path(sx, sy, sw, sh, 8.0),
            _ => rounded_rect_path(sx, sy, sw, sh, 12.0),
        };

        let fill_base = if node.is_external_neighbor {
            PALETTE.surface_neighbor
        } else if node.is_selected {
            PALETTE.surface_elevated
        } else {
            PALETTE.surface
        };
        shape = shape.fill_path(&silhouette, with_alpha(fill_base, node.opacity));

        let stripe = rounded_rect_path(sx + 2.0, sy + 2.0, sw - 4.0, (4.5 * zoom).clamp(3.0, 6.0), 3.0);
        shape = shape.fill_path(&stripe, with_alpha(accent, 0.92 * node.opacity));

        let border_col = if node.is_selected || node.is_spotlighted {
            with_alpha(accent, node.opacity)
        } else if node.is_hovered {
            with_alpha(PALETTE.border_strong, node.opacity)
        } else {
            with_alpha(PALETTE.border_subtle, node.opacity)
        };
        let border_w = if node.is_selected { 2.4 } else { 1.3 };
        shape = shape.stroke_path(&silhouette, border_w, LineCap::Round, border_col);
    }

    for pkt in &snapshot.packets {
        let pt = to_screen(pkt.position);
        let halo = circle_path(pt[0], pt[1], 14.0, 16);
        let core = circle_path(pt[0], pt[1], 6.5, 14);
        shape = shape.fill_path(&halo, PALETTE.packet_glow);
        shape = shape.fill_path(&core, PALETTE.packet_core);
    }

    shape.view_box(vw, vh)
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Path {
    let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
    let x1 = x + w;
    let y1 = y + h;
    Path::new()
        .move_to([x + r, y])
        .line_to([x1 - r, y])
        .quad_to([x1, y], [x1, y + r])
        .line_to([x1, y1 - r])
        .quad_to([x1, y1], [x1 - r, y1])
        .line_to([x + r, y1])
        .quad_to([x, y1], [x, y1 - r])
        .line_to([x, y + r])
        .quad_to([x, y], [x + r, y])
        .close()
}

fn circle_path(cx: f32, cy: f32, r: f32, steps: usize) -> Path {
    let mut path = Path::new();
    for i in 0..steps {
        let a = i as f32 * std::f32::consts::TAU / steps as f32;
        let (sin, cos) = a.sin_cos();
        let pt = [cx + cos * r, cy + sin * r];
        path = if i == 0 {
            path.move_to(pt)
        } else {
            path.line_to(pt)
        };
    }
    path.close()
}

fn draw_dashed_rect(
    mut shape: Shape,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    dash: f32,
    gap: f32,
    stroke_w: f32,
    color: Color,
) -> Shape {
    let stride = dash + gap;
    let mut cx = x;
    while cx < x + w {
        let end = (cx + dash).min(x + w);
        shape = shape.line([cx, y], [end, y], stroke_w, LineCap::Round, color);
        shape = shape.line([cx, y + h], [end, y + h], stroke_w, LineCap::Round, color);
        cx += stride;
    }
    let mut cy = y;
    while cy < y + h {
        let end = (cy + dash).min(y + h);
        shape = shape.line([x, cy], [x, end], stroke_w, LineCap::Round, color);
        shape = shape.line([x + w, cy], [x + w, end], stroke_w, LineCap::Round, color);
        cy += stride;
    }
    shape
}
