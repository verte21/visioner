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
                width += metrics.advance_width(gid).unwrap_or(size_px * 0.56);
            } else {
                width += size_px * 0.62;
            }
        }
        width
    }

    pub fn count_wrapped_lines(
        &self,
        text: &str,
        size_px: f32,
        bold: bool,
        mono: bool,
        max_line_width: f32,
    ) -> usize {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return 0;
        }
        let usable_w = max_line_width.max(48.0);
        let space_w = self.measure_width(" ", size_px, bold, mono) * 1.05;
        let mut total_lines = 0usize;

        for paragraph in trimmed.split('\n') {
            let mut words = paragraph.split_whitespace().peekable();
            if words.peek().is_none() {
                total_lines += 1;
                continue;
            }
            let mut lines_in_para = 1usize;
            let mut current_w = 0.0f32;
            for word in words {
                let word_w = self.measure_width(word, size_px, bold, mono) * 1.05;
                if current_w <= 0.0 {
                    if word_w > usable_w {
                        let extra = (word_w / usable_w).ceil() as usize;
                        lines_in_para += extra.saturating_sub(1);
                        current_w = word_w % usable_w;
                    } else {
                        current_w = word_w;
                    }
                } else if current_w + space_w + word_w <= usable_w {
                    current_w += space_w + word_w;
                } else {
                    lines_in_para += 1;
                    if word_w > usable_w {
                        let extra = (word_w / usable_w).ceil() as usize;
                        lines_in_para += extra.saturating_sub(1);
                        current_w = word_w % usable_w;
                    } else {
                        current_w = word_w;
                    }
                }
            }
            total_lines += lines_in_para;
        }
        total_lines.max(1)
    }

    pub fn measure_card_dimensions(&self, entity: &C4Entity, is_neighbor: bool) -> (f32, f32) {
        self.measure_card_dimensions_with_badge(
            entity,
            is_neighbor,
            entity.initial_badge.is_some(),
        )
    }

    pub fn measure_card_dimensions_with_badge(
        &self,
        entity: &C4Entity,
        is_neighbor: bool,
        reserve_badge: bool,
    ) -> (f32, f32) {
        let title_w = self.measure_width(&entity.label, 15.2, true, false) * 1.05;
        let tech_w = entity
            .tech
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(|t| self.measure_width(t, 11.0, false, true) * 1.05 + 20.0)
            .unwrap_or(0.0);
        let desc_w = entity
            .description
            .as_deref()
            .filter(|d| !d.trim().is_empty())
            .map(|d| (self.measure_width(d, 12.2, false, false) * 1.04).min(248.0))
            .unwrap_or(0.0);
        let badge_w = entity
            .initial_badge
            .as_deref()
            .filter(|b| !b.trim().is_empty())
            .map(|b| self.measure_width(b, 10.8, true, true) * 1.05 + 24.0)
            .unwrap_or(if reserve_badge { 128.0 } else { 0.0 });
        let kind_w = self.measure_width(entity.kind.badge_label(), 10.8, true, false) + 118.0;

        let min_w = if is_neighbor { 208.0 } else { 238.0 };
        let max_w = if is_neighbor { 278.0 } else { 314.0 };
        let content_w = title_w.max(tech_w).max(desc_w).max(badge_w).max(kind_w);
        let width = (content_w + 30.0).clamp(min_w, max_w);

        let inner_w = (width - 28.0).max(124.0);
        let title_lines = self
            .count_wrapped_lines(&entity.label, 15.2, true, false, inner_w)
            .clamp(1, 2);

        let mut height = 24.0 + 22.0 + 5.5 + (title_lines as f32 * 20.0);
        if entity.tech.as_deref().is_some_and(|t| !t.trim().is_empty()) {
            height += 5.5 + 22.0;
        }
        if let Some(desc) = entity.description.as_deref().filter(|d| !d.trim().is_empty()) {
            let lines = self
                .count_wrapped_lines(desc, 12.2, false, false, inner_w)
                .clamp(1, 3);
            height += 5.5 + (lines as f32 * 16.5);
        }
        if reserve_badge || entity.initial_badge.as_deref().is_some_and(|b| !b.trim().is_empty()) {
            height += 5.5 + 22.5;
        }
        height += 4.5;
        (width.round(), height.round())
    }
}
