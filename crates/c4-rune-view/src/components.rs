use std::sync::atomic::{AtomicBool, Ordering};

use c4_model::EntityKind;
use rune::{
    Anim, BackdropBlur, Color, Curve, Easing, El, LineCap, Path, Shape, Spring, canvas, row,
};

use crate::theme::{
    RADIUS_CONTROL, RADIUS_ISLAND, StagePalette, blend_color, with_alpha,
};

static SMOOTH_INTERACTION_MOTION: AtomicBool = AtomicBool::new(false);

pub fn set_smooth_interaction_motion(enabled: bool) {
    SMOOTH_INTERACTION_MOTION.store(enabled, Ordering::Relaxed);
}

pub fn uses_smooth_interaction_motion() -> bool {
    SMOOTH_INTERACTION_MOTION.load(Ordering::Relaxed)
}

pub fn frosted_glass_surface(base: El, pal: &StagePalette, radius: f32) -> El {
    base.radius(radius)
        .continuous_corners()
        .backdrop_blur(BackdropBlur::new(16.0).saturate(1.35))
        .fill(pal.surface_glass)
        .gradient(pal.surface_sheen_top, Color::TRANSPARENT)
        .border(1.0, pal.hairline_subtle)
        .shadow(10.0, 28.0, pal.shadow_key)
        .shadow(2.0, 6.0, pal.shadow_ambient)
}

pub fn frosted_hud_panel(base: El, pal: &StagePalette, radius: f32) -> El {
    frosted_glass_surface(base, pal, radius)
        .on_background_press(|_: &mut crate::StageViewState| {})
}

pub fn frosted_island_row(key: impl rune::IntoMemoKey, pal: &StagePalette) -> El {
    frosted_hud_panel(row().key(key), pal, RADIUS_ISLAND)
}

pub fn tactile_neutral_button(key: impl rune::IntoMemoKey, pal: &StagePalette) -> El {
    let base = row()
        .key(key)
        .min_h(28.0)
        .px(8.5)
        .py(4.5)
        .items_center()
        .justify_center()
        .radius(RADIUS_CONTROL)
        .continuous_corners()
        .cursor(rune::Cursor::Pointer)
        .fill(pal.control_idle_fill)
        .border(1.0, with_alpha(pal.hairline_subtle, 0.72))
        .hover_fill(pal.control_hover_fill)
        .hover_border(pal.hairline_hover)
        .press_fill(pal.control_press_fill);
    if uses_smooth_interaction_motion() {
        base.press_scale(0.97)
            .hover_motion(
                Curve::tween(0.11, Easing::EASE_OUT),
                Curve::tween(0.14, Easing::EASE_OUT),
            )
            .press_motion(
                Curve::tween(0.09, Easing::EASE_OUT),
                Spring::new(0.18, 0.0),
            )
    } else {
        base.hover_motion(Anim::INSTANT, Anim::INSTANT)
            .press_motion(Anim::INSTANT, Anim::INSTANT)
    }
}

pub fn tactile_accent_button(
    key: impl rune::IntoMemoKey,
    pal: &StagePalette,
    accent: Color,
    emphasized: bool,
) -> El {
    let base_alpha = if emphasized { 0.24 } else { 0.15 };
    let hover_alpha = if emphasized { 0.35 } else { 0.25 };
    let press_alpha = if emphasized { 0.44 } else { 0.32 };
    let border_alpha = if emphasized { 0.58 } else { 0.36 };
    let base = row()
        .key(key)
        .min_h(28.0)
        .px(9.5)
        .py(4.5)
        .items_center()
        .justify_center()
        .gap(5.0)
        .radius(RADIUS_CONTROL)
        .continuous_corners()
        .cursor(rune::Cursor::Pointer)
        .fill(blend_color(pal.surface_elevated, accent, base_alpha, 0.94))
        .border(1.0, with_alpha(accent, border_alpha))
        .hover_fill(blend_color(pal.surface_elevated, accent, hover_alpha, 0.98))
        .hover_border(with_alpha(accent, (border_alpha + 0.24).min(0.95)))
        .press_fill(blend_color(pal.surface_elevated, accent, press_alpha, 1.0));
    if uses_smooth_interaction_motion() {
        base.press_scale(0.97)
            .hover_motion(
                Curve::tween(0.11, Easing::EASE_OUT),
                Curve::tween(0.14, Easing::EASE_OUT),
            )
            .press_motion(
                Curve::tween(0.09, Easing::EASE_OUT),
                Spring::new(0.18, 0.0),
            )
    } else {
        base.hover_motion(Anim::INSTANT, Anim::INSTANT)
            .press_motion(Anim::INSTANT, Anim::INSTANT)
    }
}

pub fn render_entity_kind_glyph(kind: EntityKind, ink: Color) -> El {
    render_entity_kind_glyph_sized(kind, ink, 13.0)
}

pub fn render_entity_kind_glyph_sized(kind: EntityKind, ink: Color, sz: f32) -> El {
    let shape = build_kind_glyph_shape(kind, ink);
    canvas(shape).size(sz, sz)
}

fn build_kind_glyph_shape(kind: EntityKind, ink: Color) -> Shape {
    let mut s = Shape::new();
    let w = 1.35;
    match kind {
        EntityKind::Actor => {
            let head = circle_outline(6.5, 4.0, 2.3, 12);
            let shoulders = Path::new()
                .move_to([2.2, 11.4])
                .quad_to([2.6, 7.8], [6.5, 7.8])
                .quad_to([10.4, 7.8], [10.8, 11.4]);
            s = s
                .stroke_path(&head, w, LineCap::Round, ink)
                .stroke_path(&shoulders, w, LineCap::Round, ink);
        }
        EntityKind::Database | EntityKind::Storage => {
            let top = ellipse_outline(6.5, 3.3, 4.3, 1.7, 14);
            let body = Path::new()
                .move_to([2.2, 3.3])
                .line_to([2.2, 9.7])
                .quad_to([6.5, 11.8], [10.8, 9.7])
                .line_to([10.8, 3.3]);
            let mid = Path::new()
                .move_to([2.2, 6.5])
                .quad_to([6.5, 8.4], [10.8, 6.5]);
            s = s
                .stroke_path(&top, w, LineCap::Round, ink)
                .stroke_path(&body, w, LineCap::Round, ink)
                .stroke_path(&mid, 1.15, LineCap::Round, with_alpha(ink, 0.72));
        }
        EntityKind::Queue | EntityKind::Buffer => {
            let outer = rounded_box_outline(1.6, 3.0, 9.8, 7.0, 2.4);
            let chev1 = Path::new()
                .move_to([4.3, 4.9])
                .line_to([6.1, 6.5])
                .line_to([4.3, 8.1]);
            let chev2 = Path::new()
                .move_to([7.1, 4.9])
                .line_to([8.9, 6.5])
                .line_to([7.1, 8.1]);
            s = s
                .stroke_path(&outer, w, LineCap::Round, ink)
                .stroke_path(&chev1, 1.25, LineCap::Round, ink)
                .stroke_path(&chev2, 1.25, LineCap::Round, ink);
        }
        EntityKind::Cache => {
            let bolt = Path::new()
                .move_to([7.3, 1.6])
                .line_to([3.3, 7.0])
                .line_to([6.3, 7.0])
                .line_to([5.5, 11.4])
                .line_to([9.7, 5.8])
                .line_to([6.7, 5.8])
                .close();
            s = s.stroke_path(&bolt, 1.25, LineCap::Round, ink);
        }
        EntityKind::ExternalSystem => {
            let box_p = Path::new()
                .move_to([9.4, 7.4])
                .line_to([9.4, 10.6])
                .line_to([2.4, 10.6])
                .line_to([2.4, 3.6])
                .line_to([5.6, 3.6]);
            let arrow = Path::new()
                .move_to([7.2, 2.2])
                .line_to([10.8, 2.2])
                .line_to([10.8, 5.8]);
            s = s
                .stroke_path(&box_p, w, LineCap::Round, ink)
                .stroke_path(&arrow, w, LineCap::Round, ink)
                .line([5.6, 7.4], [10.6, 2.4], w, LineCap::Round, ink);
        }
        EntityKind::SoftwareSystem => {
            let b1 = rounded_box_outline(1.8, 1.8, 4.0, 4.0, 1.1);
            let b2 = rounded_box_outline(7.2, 1.8, 4.0, 4.0, 1.1);
            let b3 = rounded_box_outline(1.8, 7.2, 4.0, 4.0, 1.1);
            let b4 = rounded_box_outline(7.2, 7.2, 4.0, 4.0, 1.1);
            s = s
                .stroke_path(&b1, 1.25, LineCap::Round, ink)
                .stroke_path(&b2, 1.25, LineCap::Round, ink)
                .stroke_path(&b3, 1.25, LineCap::Round, ink)
                .stroke_path(&b4, 1.25, LineCap::Round, with_alpha(ink, 0.72));
        }
        EntityKind::WebApp | EntityKind::Mobile => {
            let win = rounded_box_outline(1.8, 2.3, 9.4, 8.4, 1.8);
            s = s
                .stroke_path(&win, w, LineCap::Round, ink)
                .line([2.0, 4.9], [11.0, 4.9], 1.15, LineCap::Round, with_alpha(ink, 0.75));
        }
        EntityKind::Service
        | EntityKind::Worker
        | EntityKind::Component
        | EntityKind::State
        | EntityKind::Concept => {
            let hex = Path::new()
                .move_to([6.5, 1.7])
                .line_to([10.8, 4.1])
                .line_to([10.8, 8.9])
                .line_to([6.5, 11.3])
                .line_to([2.2, 8.9])
                .line_to([2.2, 4.1])
                .close();
            let core = circle_outline(6.5, 6.5, 1.5, 10);
            s = s
                .stroke_path(&hex, w, LineCap::Round, ink)
                .fill_path(&core, with_alpha(ink, 0.85));
        }
    }
    s.view_box(13.0, 13.0)
}

fn circle_outline(cx: f32, cy: f32, r: f32, steps: usize) -> Path {
    ellipse_outline(cx, cy, r, r, steps)
}

fn ellipse_outline(cx: f32, cy: f32, rx: f32, ry: f32, steps: usize) -> Path {
    let mut p = Path::new();
    for i in 0..steps {
        let a = i as f32 * std::f32::consts::TAU / steps as f32;
        let (sin, cos) = a.sin_cos();
        let pt = [cx + cos * rx, cy + sin * ry];
        p = if i == 0 { p.move_to(pt) } else { p.line_to(pt) };
    }
    p.close()
}

fn rounded_box_outline(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let rad = r.min(w * 0.5).min(h * 0.5);
    let x1 = x + w;
    let y1 = y + h;
    Path::new()
        .move_to([x + rad, y])
        .line_to([x1 - rad, y])
        .quad_to([x1, y], [x1, y + rad])
        .line_to([x1, y1 - rad])
        .quad_to([x1, y1], [x1 - rad, y1])
        .line_to([x + rad, y1])
        .quad_to([x, y1], [x, y1 - rad])
        .line_to([x, y + rad])
        .quad_to([x, y], [x + rad, y])
        .close()
}
