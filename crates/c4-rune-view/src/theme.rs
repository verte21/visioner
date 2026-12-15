use c4_model::{AccentTone, EntityKind};
use rune::Color;

pub struct StagePalette {
    pub canvas_bg: Color,
    pub grid_dot: Color,
    pub surface: Color,
    pub surface_elevated: Color,
    pub surface_neighbor: Color,
    pub border_subtle: Color,
    pub border_strong: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub edge_default: Color,
    pub edge_highlight: Color,
    pub packet_glow: Color,
    pub packet_core: Color,
    pub todo_coral: Color,
}

pub const PALETTE: StagePalette = StagePalette {
    canvas_bg: Color { r: 0.043, g: 0.055, b: 0.078, a: 1.0 },
    grid_dot: Color { r: 0.145, g: 0.180, b: 0.245, a: 0.55 },
    surface: Color { r: 0.082, g: 0.102, b: 0.145, a: 0.96 },
    surface_elevated: Color { r: 0.105, g: 0.132, b: 0.188, a: 0.97 },
    surface_neighbor: Color { r: 0.068, g: 0.082, b: 0.115, a: 0.90 },
    border_subtle: Color { r: 0.200, g: 0.248, b: 0.340, a: 0.85 },
    border_strong: Color { r: 0.380, g: 0.640, b: 1.000, a: 0.95 },
    text_primary: Color { r: 0.925, g: 0.945, b: 0.975, a: 1.0 },
    text_secondary: Color { r: 0.680, g: 0.740, b: 0.840, a: 1.0 },
    text_muted: Color { r: 0.480, g: 0.545, b: 0.660, a: 1.0 },
    edge_default: Color { r: 0.360, g: 0.440, b: 0.580, a: 0.85 },
    edge_highlight: Color { r: 0.220, g: 0.780, b: 0.960, a: 1.0 },
    packet_glow: Color { r: 0.220, g: 0.820, b: 1.000, a: 0.35 },
    packet_core: Color { r: 0.420, g: 0.930, b: 1.000, a: 1.0 },
    todo_coral: Color { r: 0.955, g: 0.247, b: 0.369, a: 1.0 },
};

pub fn accent_color(tone: AccentTone) -> Color {
    match tone {
        AccentTone::Blue => Color { r: 0.231, g: 0.510, b: 0.965, a: 1.0 },
        AccentTone::Cyan => Color { r: 0.024, g: 0.714, b: 0.831, a: 1.0 },
        AccentTone::Emerald => Color { r: 0.063, g: 0.725, b: 0.506, a: 1.0 },
        AccentTone::Amber => Color { r: 0.961, g: 0.620, b: 0.043, a: 1.0 },
        AccentTone::Rose => Color { r: 0.957, g: 0.247, b: 0.369, a: 1.0 },
        AccentTone::Violet => Color { r: 0.545, g: 0.361, b: 0.965, a: 1.0 },
        AccentTone::Indigo => Color { r: 0.388, g: 0.400, b: 0.945, a: 1.0 },
        AccentTone::Slate => Color { r: 0.580, g: 0.639, b: 0.722, a: 1.0 },
    }
}

pub fn entity_accent(kind: EntityKind, override_tone: Option<AccentTone>) -> Color {
    if let Some(tone) = override_tone {
        return accent_color(tone);
    }
    match kind {
        EntityKind::Actor => accent_color(AccentTone::Indigo),
        EntityKind::ExternalSystem => accent_color(AccentTone::Violet),
        EntityKind::SoftwareSystem => accent_color(AccentTone::Blue),
        EntityKind::Service | EntityKind::WebApp | EntityKind::Mobile | EntityKind::Worker => {
            accent_color(AccentTone::Cyan)
        }
        EntityKind::Database | EntityKind::Storage => accent_color(AccentTone::Emerald),
        EntityKind::Cache | EntityKind::Queue | EntityKind::Buffer => accent_color(AccentTone::Amber),
        EntityKind::Component => accent_color(AccentTone::Blue),
        EntityKind::State => accent_color(AccentTone::Violet),
        EntityKind::Concept => accent_color(AccentTone::Cyan),
    }
}

pub fn with_alpha(c: Color, alpha: f32) -> Color {
    Color {
        r: c.r,
        g: c.g,
        b: c.b,
        a: (c.a * alpha).clamp(0.0, 1.0),
    }
}

pub fn ui_font(size: f32, weight: f32) -> rune::TextStyle {
    rune::TextStyle::new(size, weight).lh((size * 1.3).round())
}
