use c4_model::C4Entity;
use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size};

pub const ROBOTO_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Regular.ttf");
pub const ROBOTO_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Bold.ttf");
pub const FIRA_CODE_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/FiraCode-Regular.ttf");

pub struct EmbeddedFontMetrics {
    regular: skrifa::FontRef<'static>,
    bold: skrifa::FontRef<'static>,
    mono: skrifa::FontRef<'static>,
}

impl EmbeddedFontMetrics {
    pub fn load() -> Self {
        Self {
            regular: skrifa::FontRef::new(ROBOTO_REGULAR).expect("valid embedded Roboto-Regular"),
            bold: skrifa::FontRef::new(ROBOTO_BOLD).expect("valid embedded Roboto-Bold"),
            mono: skrifa::FontRef::new(FIRA_CODE_REGULAR).expect("valid embedded FiraCode-Regular"),
        }
    }

    pub fn measure_width(&self, text: &str, size_px: f32, bold: bool, mono: bool) -> f32 {
        let font = if mono {
            &self.mono
        } else if bold {
            &self.bold
        } else {
            &self.regular
        };
        let charmap = font.charmap();
        let metrics = font.glyph_metrics(Size::new(size_px), LocationRef::default());
        let mut width = 0.0f32;
        for ch in text.chars() {
            if let Some(gid) = charmap.map(ch) {
                width += metrics.advance_width(gid).unwrap_or(size_px * 0.55);
            } else {
                width += size_px * 0.55;
            }
        }
        width
    }

    pub fn measure_card_dimensions(&self, entity: &C4Entity, is_neighbor: bool) -> (f32, f32) {
        let title_w = self.measure_width(&entity.label, 15.0, true, false);
        let tech_w = entity
            .tech
            .as_deref()
            .map(|t| self.measure_width(t, 11.5, false, true))
            .unwrap_or(0.0);
        let desc_w = entity
            .description
            .as_deref()
            .map(|d| self.measure_width(d, 11.5, false, false).min(240.0))
            .unwrap_or(0.0);
        let kind_w = self.measure_width(entity.kind.badge_label(), 10.5, true, true) + 20.0;

        let min_w = if is_neighbor { 170.0 } else { 200.0 };
        let max_w = if is_neighbor { 250.0 } else { 290.0 };
        let content_w = title_w.max(tech_w).max(desc_w).max(kind_w);
        let width = (content_w + 36.0).clamp(min_w, max_w);

        let mut height = if is_neighbor { 74.0 } else { 88.0 };
        if entity.tech.is_some() {
            height += 16.0;
        }
        if let Some(desc) = &entity.description {
            let lines = ((self.measure_width(desc, 11.5, false, false) / (width - 32.0)).ceil()
                as usize)
                .clamp(1, 2);
            height += lines as f32 * 15.0;
        }
        if !entity.todos.is_empty() || entity.initial_badge.is_some() {
            height += 14.0;
        }
        (width.round(), height.round())
    }
}
