use c4_layout::Point;
use c4_model::AccentTone;
use c4_portal_choreography::RenderSceneSnapshot;
use rune::{Color, LineCap, Path, Shape};

use crate::theme::{
    C4AltitudeLevel, RADIUS_CARD, accent_color, active_theme, blend_color, entity_accent, palette,
    with_alpha,
};

pub fn build_scene_canvas_shape(snapshot: &RenderSceneSnapshot, viewport: (f32, f32)) -> Shape {
    let pal = palette();
    let (vw, vh) = (viewport.0.max(1.0), viewport.1.max(1.0));
    let zoom = snapshot.camera_zoom.max(0.04);
    let pan = snapshot.camera_pan;

    let to_screen = |pt: Point| -> [f32; 2] { [pt.x * zoom + pan.x, pt.y * zoom + pan.y] };

    let mut shape = Shape::new();

    let base_screen = (44.0 * zoom).max(1e-3);
    let octave = (28.0 / base_screen).log2().ceil();
    let sub_step = base_screen * 2.0f32.powf(octave);
    let sub_fade = ((sub_step - 28.0) / 28.0).clamp(0.0, 1.0);
    if pan.x.is_finite() && pan.y.is_finite() && sub_step.is_finite() && sub_step >= 2.0 {
        let max_cols = ((vw / sub_step).ceil() as i32 + 4).clamp(1, 512);
        let max_rows = ((vh / sub_step).ceil() as i32 + 4).clamp(1, 512);
        let raw_ix = -pan.x / sub_step;
        let raw_iy = -pan.y / sub_step;
        let (first_ix, origin_x) = if raw_ix.abs() < 1.0e6 {
            let ix0 = raw_ix.ceil() as i32;
            (ix0, pan.x + ix0 as f32 * sub_step)
        } else {
            let rem = pan.x.rem_euclid(2.0 * sub_step);
            (0, if rem > sub_step { rem - 2.0 * sub_step } else { rem })
        };
        let (first_iy, origin_y) = if raw_iy.abs() < 1.0e6 {
            let iy0 = raw_iy.ceil() as i32;
            (iy0, pan.y + iy0 as f32 * sub_step)
        } else {
            let rem = pan.y.rem_euclid(2.0 * sub_step);
            (0, if rem > sub_step { rem - 2.0 * sub_step } else { rem })
        };

        for col_step in 0..max_cols {
            let gx = origin_x + col_step as f32 * sub_step;
            if gx >= vw {
                break;
            }
            if gx < -2.0 {
                continue;
            }
            let even_x = (first_ix + col_step).rem_euclid(2) == 0;
            for row_step in 0..max_rows {
                let gy = origin_y + row_step as f32 * sub_step;
                if gy >= vh {
                    break;
                }
                if gy < -2.0 {
                    continue;
                }
                let is_major = even_x && (first_iy + row_step).rem_euclid(2) == 0;
                let (dot_color, dot_size) = if is_major {
                    (pal.grid_dot_major, 1.6)
                } else {
                    (
                        with_alpha(pal.grid_dot_minor, pal.grid_dot_minor.a * sub_fade),
                        1.3,
                    )
                };
                if dot_color.a > 0.015 {
                    shape =
                        shape.line([gx, gy], [gx + 0.1, gy], dot_size, LineCap::Round, dot_color);
                }
            }
        }
    }

    if let Some(ref boundary) = snapshot.boundary {
        let bx = boundary.world_rect.x * zoom + pan.x;
        let by = boundary.world_rect.y * zoom + pan.y;
        let bw = boundary.world_rect.width * zoom;
        let bh = boundary.world_rect.height * zoom;
        let radius = 18.0 * zoom.clamp(0.55, 1.35);
        let vis = boundary.border_alpha.clamp(0.0, 1.0);
        let altitude_color = accent_color(
            C4AltitudeLevel::from_active_scope(snapshot.active_scope.as_ref()).accent_tone(),
        );
        let stage_lift_alpha = if active_theme().is_light() {
            0.56 * vis
        } else {
            0.36 * vis
        };

        let rect_path = rounded_rect_path(bx, by, bw, bh, radius);
        if vis > 0.02 {
            shape = shape.fill_path(&rect_path, with_alpha(pal.surface_elevated, stage_lift_alpha));
            shape = shape.fill_path(&rect_path, with_alpha(altitude_color, 0.065 * vis));
            shape = draw_dashed_rounded_border(
                shape,
                bx,
                by,
                bw,
                bh,
                radius,
                9.0,
                6.0,
                1.6,
                with_alpha(altitude_color, 0.76 * vis),
            );
        }
    }

    for edge in &snapshot.edges {
        if edge.opacity < 0.02 {
            continue;
        }
        let p0 = to_screen(edge.curve.p0);
        let p1 = to_screen(edge.curve.p1);
        let p2 = to_screen(edge.curve.p2);
        let tip = to_screen(edge.curve.p3);
        let tan = edge.curve.eval_tangent(0.985);
        let arrow_len = (10.5 * zoom).clamp(8.0, 13.5);
        let arrow_w = arrow_len * 0.50;
        let wire_end = [
            tip[0] - tan.x * (arrow_len * 0.52),
            tip[1] - tan.y * (arrow_len * 0.52),
        ];
        let path = Path::new().move_to(p0).cubic_to(p1, p2, wire_end);

        let edge_impact_flash = snapshot
            .packets
            .iter()
            .filter(|pkt| {
                pkt.from.is_same_or_descendant_of(&edge.from)
                    && pkt.to.is_same_or_descendant_of(&edge.to)
            })
            .filter_map(|pkt| pkt.impact_progress)
            .map(|u| (1.0 - (u / 0.36).clamp(0.0, 1.0)).powi(2))
            .fold(0.0f32, f32::max);

        if edge.highlighted {
            shape = shape.stroke_path(
                &path,
                6.5 + 2.0 * edge_impact_flash,
                LineCap::Round,
                with_alpha(
                    pal.edge_highlight,
                    (0.16 + 0.14 * edge_impact_flash) * edge.opacity,
                ),
            );
        }

        let base_stroke = if edge.highlighted {
            with_alpha(pal.edge_highlight, edge.opacity)
        } else {
            with_alpha(pal.edge_default, edge.opacity)
        };
        let stroke_color = if edge_impact_flash > 0.01 {
            blend_color(base_stroke, pal.text_primary, 0.55 * edge_impact_flash, 1.0)
        } else {
            base_stroke
        };
        let stroke_w = if edge.highlighted { 2.25 } else { 1.55 };
        shape = shape.stroke_path(&path, stroke_w, LineCap::Round, stroke_color);

        let origin_dot = circle_path(p0[0], p0[1], 2.35 * zoom.clamp(0.78, 1.15), 10);
        shape = shape.fill_path(&origin_dot, base_stroke);

        let base = [tip[0] - tan.x * arrow_len, tip[1] - tan.y * arrow_len];
        let notch = [
            tip[0] - tan.x * (arrow_len * 0.76),
            tip[1] - tan.y * (arrow_len * 0.76),
        ];
        let perp = [-tan.y, tan.x];
        let left = [base[0] + perp[0] * arrow_w, base[1] + perp[1] * arrow_w];
        let right = [base[0] - perp[0] * arrow_w, base[1] - perp[1] * arrow_w];
        let head = Path::new()
            .move_to(tip)
            .line_to(left)
            .line_to(notch)
            .line_to(right)
            .close();
        shape = shape.fill_path(&head, stroke_color);
    }

    shape.view_box(vw, vh)
}

pub fn build_foreground_fx_shape(
    snapshot: &RenderSceneSnapshot,
    viewport: (f32, f32),
) -> Option<Shape> {
    let has_fx = !snapshot.packets.is_empty()
        || snapshot.nodes.iter().any(|n| {
            n.arrival_pulse > 0.005
                || n.arrival_flash > 0.005
                || n.landing_pulse > 0.005
                || n.origin_echo_pulse > 0.005
                || n.target_highlight > 0.005
        });
    if !has_fx {
        return None;
    }

    let pal = palette();
    let (vw, vh) = (viewport.0.max(1.0), viewport.1.max(1.0));
    let zoom = snapshot.camera_zoom.max(0.04);
    let pan = snapshot.camera_pan;
    let zoom_scale = zoom.clamp(0.70, 1.20);
    let to_screen = |pt: Point| -> [f32; 2] { [pt.x * zoom + pan.x, pt.y * zoom + pan.y] };

    let mut shape = Shape::new();

    for node in &snapshot.nodes {
        if node.is_ghost {
            continue;
        }
        let has_arrival = node.arrival_pulse > 0.005;
        let has_landing = node.landing_pulse > 0.005;
        let has_origin_echo = node.origin_echo_pulse > 0.005;
        let has_target_lock = node.target_highlight > 0.005;
        if !has_arrival && !has_landing && !has_origin_echo && !has_target_lock {
            continue;
        }
        let accent = entity_accent(node.entity.kind, node.runtime_accent);
        let cx = (node.world_rect.x + node.world_rect.width * 0.5) * zoom + pan.x;
        let cy = (node.world_rect.y + node.world_rect.height * 0.5) * zoom + pan.y;
        let sw = node.world_rect.width * zoom * node.scale;
        let sh = node.world_rect.height * zoom * node.scale;
        let sx = cx - sw * 0.5;
        let sy = cy - sh * 0.5;
        let cw = node.canonical_rect.width.max(1.0);
        let ch = node.canonical_rect.height.max(1.0);
        let card_render_scale = (sw / cw).min(sh / ch).max(0.05);

        if has_arrival {
            let p = node.arrival_pulse.clamp(0.0, 1.0);
            let eased_expand = 1.0 - (1.0 - p).powi(4);
            let fade = (1.0 - p).powf(2.15) * node.opacity;
            if fade > 0.01 {
                let glow_pad = (1.2 + 12.5 * eased_expand) * zoom_scale;
                let concentric_radius = RADIUS_CARD * card_render_scale + glow_pad;
                let ripple_path = rounded_rect_path(
                    sx - glow_pad,
                    sy - glow_pad,
                    sw + glow_pad * 2.0,
                    sh + glow_pad * 2.0,
                    concentric_radius,
                );
                shape = shape.stroke_path(
                    &ripple_path,
                    4.6 * zoom_scale,
                    LineCap::Round,
                    with_alpha(pal.edge_highlight, fade * 0.19),
                );
                shape = shape.stroke_path(
                    &ripple_path,
                    1.75 * zoom_scale,
                    LineCap::Round,
                    with_alpha(accent, fade * 0.72),
                );
            }
        }

        if has_landing {
            let p = node.landing_pulse.clamp(0.0, 1.0);
            let ease_out_cubic = 1.0 - (1.0 - p).powi(3);
            let fade = (p * std::f32::consts::PI).sin().powf(0.85) * node.opacity;
            if fade > 0.01 {
                let lock_pad = (2.5 + 16.0 * (1.0 - ease_out_cubic)) * zoom_scale;
                let concentric_radius = RADIUS_CARD * card_render_scale + lock_pad;
                let lock_path = rounded_rect_path(
                    sx - lock_pad,
                    sy - lock_pad,
                    sw + lock_pad * 2.0,
                    sh + lock_pad * 2.0,
                    concentric_radius,
                );
                shape = shape.stroke_path(
                    &lock_path,
                    5.0 * zoom_scale,
                    LineCap::Round,
                    with_alpha(pal.edge_highlight, fade * 0.24),
                );
                shape = shape.stroke_path(
                    &lock_path,
                    2.0 * zoom_scale,
                    LineCap::Round,
                    with_alpha(accent, fade * 0.90),
                );
            }
        }

        if has_origin_echo {
            let p = node.origin_echo_pulse.clamp(0.0, 1.0);
            let fade = (1.0 - p).powf(1.6) * node.opacity;
            if fade > 0.01 {
                let echo_pad = (15.0 * (1.0 - p) + 2.0) * zoom_scale;
                let concentric_radius = RADIUS_CARD * card_render_scale + echo_pad;
                let echo_path = rounded_rect_path(
                    sx - echo_pad,
                    sy - echo_pad,
                    sw + echo_pad * 2.0,
                    sh + echo_pad * 2.0,
                    concentric_radius,
                );
                let echo_accent = accent_color(AccentTone::Violet);
                shape = shape.stroke_path(
                    &echo_path,
                    5.2 * zoom_scale,
                    LineCap::Round,
                    with_alpha(echo_accent, fade * 0.18),
                );
                shape = shape.stroke_path(
                    &echo_path,
                    2.2 * zoom_scale,
                    LineCap::Round,
                    with_alpha(echo_accent, fade * 0.72),
                );
            }
        }

        if has_target_lock {
            let th = node.target_highlight.clamp(0.0, 1.0);
            let fade = th * node.opacity;
            if fade > 0.01 {
                let lock_pad = (3.0 + 9.0 * (1.0 - th)) * zoom_scale;
                let concentric_radius = RADIUS_CARD * card_render_scale + lock_pad;
                let target_path = rounded_rect_path(
                    sx - lock_pad,
                    sy - lock_pad,
                    sw + lock_pad * 2.0,
                    sh + lock_pad * 2.0,
                    concentric_radius,
                );
                let bright = blend_color(accent, pal.edge_highlight, 0.48, 1.0);
                shape = shape.stroke_path(
                    &target_path,
                    6.2 * zoom_scale,
                    LineCap::Round,
                    with_alpha(accent, fade * 0.28),
                );
                shape = shape.stroke_path(
                    &target_path,
                    2.2 * zoom_scale,
                    LineCap::Round,
                    with_alpha(bright, fade * 0.95),
                );
            }
        }
    }

    for pkt in &snapshot.packets {
        if pkt.launch_flare > 0.015 {
            let p0 = to_screen(pkt.curve.p0);
            let ring_r = (2.6 + 6.8 * (1.0 - pkt.launch_flare)) * zoom_scale;
            let ring = circle_path(p0[0], p0[1], ring_r, 14);
            shape = shape.stroke_path(
                &ring,
                1.4 * zoom_scale,
                LineCap::Round,
                with_alpha(pal.edge_highlight, pkt.launch_flare * 0.62),
            );
        }

        let trail_span = (pkt.curve_t - pkt.trail_start_t).max(0.0);
        if pkt.opacity > 0.015 && trail_span > 0.003 {
            const SEGMENTS: usize = 14;
            for seg in 0..SEGMENTS {
                let frac0 = seg as f32 / SEGMENTS as f32;
                let frac1 = (seg + 1) as f32 / SEGMENTS as f32;
                let t0 = pkt.trail_start_t + trail_span * frac0;
                let t1 = pkt.trail_start_t + trail_span * frac1;
                let p0 = to_screen(pkt.curve.eval_point(t0));
                let p1 = to_screen(pkt.curve.eval_point(t1));
                let taper = frac1 * frac1;
                shape = shape.line(
                    p0,
                    p1,
                    (1.1 + 3.2 * frac1) * zoom_scale,
                    LineCap::Round,
                    with_alpha(pal.edge_highlight, 0.58 * taper * pkt.opacity),
                );
                if frac1 > 0.62 {
                    let core_taper = ((frac1 - 0.62) / 0.38).powi(2);
                    shape = shape.line(
                        p0,
                        p1,
                        (0.9 + 1.4 * core_taper) * zoom_scale,
                        LineCap::Round,
                        with_alpha(pal.text_primary, 0.62 * core_taper * pkt.opacity),
                    );
                }
            }
        }

        if let Some(hold_t) = pkt.impact_progress {
            let flare_u = (hold_t / 0.44).clamp(0.0, 1.0);
            if flare_u < 1.0 {
                let contact = to_screen(pkt.curve.p3);
                let expand = 1.0 - (1.0 - flare_u).powi(3);
                let flare_alpha = (1.0 - flare_u).powf(2.0);
                let ring_r = (3.2 + 13.0 * expand) * zoom_scale;
                let contact_ring = circle_path(contact[0], contact[1], ring_r, 18);
                shape = shape.stroke_path(
                    &contact_ring,
                    (1.9 - 0.8 * expand) * zoom_scale,
                    LineCap::Round,
                    with_alpha(pal.packet_core, 0.78 * flare_alpha),
                );
                let spark_r = (4.8 * (1.0 - expand * 0.75)) * zoom_scale;
                if spark_r > 0.6 {
                    let spark = circle_path(contact[0], contact[1], spark_r, 12);
                    shape = shape.fill_path(
                        &spark,
                        with_alpha(pal.text_primary, 0.88 * flare_alpha),
                    );
                }
            }
        }

        if pkt.opacity > 0.02 && pkt.head_scale > 0.08 {
            let pt = to_screen(pkt.position);
            let orb_scale = zoom_scale * pkt.head_scale;
            let halo = circle_path(pt[0], pt[1], 12.5 * orb_scale, 18);
            let ring = circle_path(pt[0], pt[1], 5.6 * orb_scale, 14);
            let core = circle_path(pt[0], pt[1], 2.8 * orb_scale, 12);
            shape = shape.fill_path(
                &halo,
                with_alpha(pal.packet_glow, pal.packet_glow.a * pkt.opacity),
            );
            shape = shape.fill_path(&ring, with_alpha(pal.packet_core, 0.95 * pkt.opacity));
            shape = shape.fill_path(&core, with_alpha(pal.text_primary, 0.99 * pkt.opacity));
        }
    }

    Some(shape.view_box(vw, vh))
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

#[allow(clippy::too_many_arguments)]
fn draw_dashed_rounded_border(
    mut shape: Shape,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    dash: f32,
    gap: f32,
    stroke_w: f32,
    color: Color,
) -> Shape {
    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0
    {
        return shape;
    }
    let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
    let stride = (dash + gap).max(2.0);

    let mut cx = (x + r).max(-64.0);
    let top_end = (x + w - r).max(cx).min(8192.0);
    let mut guard_x = 0usize;
    while cx < top_end && guard_x < 1024 {
        let end = (cx + dash).min(top_end);
        shape = shape.line([cx, y], [end, y], stroke_w, LineCap::Round, color);
        shape = shape.line([cx, y + h], [end, y + h], stroke_w, LineCap::Round, color);
        cx += stride;
        guard_x += 1;
    }

    let mut cy = (y + r).max(-64.0);
    let side_end = (y + h - r).max(cy).min(8192.0);
    let mut guard_y = 0usize;
    while cy < side_end && guard_y < 1024 {
        let end = (cy + dash).min(side_end);
        shape = shape.line([x, cy], [x, end], stroke_w, LineCap::Round, color);
        shape = shape.line([x + w, cy], [x + w, end], stroke_w, LineCap::Round, color);
        cy += stride;
        guard_y += 1;
    }

    if r > 2.0 {
        let tl = Path::new().move_to([x, y + r]).quad_to([x, y], [x + r, y]);
        let tr = Path::new()
            .move_to([x + w - r, y])
            .quad_to([x + w, y], [x + w, y + r]);
        let br = Path::new()
            .move_to([x + w, y + h - r])
            .quad_to([x + w, y + h], [x + w - r, y + h]);
        let bl = Path::new()
            .move_to([x + r, y + h])
            .quad_to([x, y + h], [x, y + h - r]);
        shape = shape
            .stroke_path(&tl, stroke_w, LineCap::Round, color)
            .stroke_path(&tr, stroke_w, LineCap::Round, color)
            .stroke_path(&br, stroke_w, LineCap::Round, color)
            .stroke_path(&bl, stroke_w, LineCap::Round, color);
    }

    shape
}
