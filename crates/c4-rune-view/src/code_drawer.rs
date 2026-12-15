use std::fs;
use std::path::Path;

use c4_model::SourceLocation;
use rune::{Color, El, col, el, row, text};
use rune_highlights::{HighlightSession, Lang};

use crate::theme::{PALETTE, accent_color, ui_font, with_alpha};

#[derive(Debug, Clone)]
pub struct CodePreviewLine {
    pub line_number: u32,
    pub content: String,
    pub is_highlighted: bool,
    pub primary_token: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LoadedCodePreview {
    pub location: SourceLocation,
    pub resolved_path: String,
    pub lines: Vec<CodePreviewLine>,
}

pub fn load_code_preview(workspace_root: &Path, location: &SourceLocation) -> LoadedCodePreview {
    let candidate = Path::new(&location.path);
    let full_path = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        workspace_root.join(candidate)
    };

    let raw = match fs::read_to_string(&full_path) {
        Ok(content) => content,
        Err(err) => {
            return LoadedCodePreview {
                location: location.clone(),
                resolved_path: full_path.display().to_string(),
                lines: vec![CodePreviewLine {
                    line_number: location.start_line,
                    content: format!("Unable to read {}: {err}", full_path.display()),
                    is_highlighted: true,
                    primary_token: None,
                }],
            };
        }
    };

    let lang = full_path
        .extension()
        .and_then(|e| e.to_str())
        .and_then(Lang::from_name)
        .unwrap_or(Lang::AUTO);
    let mut session = HighlightSession::new(lang, &raw);
    session.flush();

    let all_lines: Vec<&str> = raw.lines().collect();
    let target_start = location.start_line.max(1);
    let target_end = location.end_line.unwrap_or(target_start + 4);
    let window_start = target_start.saturating_sub(6).max(1) as usize;
    let window_end = ((target_end + 12) as usize).min(all_lines.len());

    let mut lines = Vec::new();
    let mut tokens = Vec::new();
    for line_idx in (window_start.saturating_sub(1))..window_end {
        let line_no = (line_idx + 1) as u32;
        tokens.clear();
        let _ = session.line_tokens_into(line_idx, &mut tokens);
        let primary_token = tokens.first().map(|(_, tok)| tok.name().to_string());
        lines.push(CodePreviewLine {
            line_number: line_no,
            content: all_lines[line_idx].to_string(),
            is_highlighted: line_no >= target_start && line_no <= target_end,
            primary_token,
        });
    }

    LoadedCodePreview {
        location: location.clone(),
        resolved_path: full_path.display().to_string(),
        lines,
    }
}

pub fn render_code_drawer<S: 'static>(
    preview: &LoadedCodePreview,
    on_close: impl Fn(&mut S) + 'static,
    on_open_editor: impl Fn(&mut S) + 'static,
) -> El {
    let header = row()
        .w_full()
        .gap(8.0)
        .child(
            text(format!("C4 Code  {}", preview.location.display_compact()))
                .font(ui_font(12.5, 560.0))
                .color(PALETTE.text_primary),
        )
        .child(
            el().key("code-open-btn")
                .px(8.0)
                .py(3.0)
                .radius(6.0)
                .fill(with_alpha(accent_color(c4_model::AccentTone::Cyan), 0.22))
                .on_press(on_open_editor)
                .child(
                    text("Open (o)")
                        .font(ui_font(11.0, 500.0))
                        .color(PALETTE.text_primary),
                ),
        )
        .child(
            el().key("code-close-btn")
                .px(8.0)
                .py(3.0)
                .radius(6.0)
                .fill(with_alpha(PALETTE.border_subtle, 0.35))
                .on_press(on_close)
                .child(
                    text("Close (Bksp)")
                        .font(ui_font(11.0, 460.0))
                        .color(PALETTE.text_secondary),
                ),
        );

    let mut code_col = col().w_full().gap(2.0);
    for line in &preview.lines {
        let line_color = match line.primary_token.as_deref() {
            Some(tok) if tok.starts_with("keyword") => accent_color(c4_model::AccentTone::Violet),
            Some(tok) if tok.starts_with("string") => accent_color(c4_model::AccentTone::Emerald),
            Some(tok) if tok.starts_with("comment") => PALETTE.text_muted,
            Some(tok) if tok.starts_with("type") => accent_color(c4_model::AccentTone::Amber),
            _ => PALETTE.text_primary,
        };
        let row_bg = if line.is_highlighted {
            with_alpha(accent_color(c4_model::AccentTone::Blue), 0.22)
        } else {
            Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }
        };
        code_col = code_col.child(
            row()
                .w_full()
                .gap(10.0)
                .px(6.0)
                .py(1.5)
                .radius(4.0)
                .fill(row_bg)
                .child(
                    text(format!("{:>4}", line.line_number))
                        .font(ui_font(11.0, 440.0))
                        .color(PALETTE.text_muted),
                )
                .child(
                    text(line.content.clone())
                        .font(ui_font(11.5, 440.0))
                        .color(line_color),
                ),
        );
    }

    col()
        .key("hud-code-drawer")
        .w(560.0)
        .padding(14.0)
        .gap(10.0)
        .radius(12.0)
        .fill(PALETTE.surface_elevated)
        .border(1.2, PALETTE.border_strong)
        .child(header)
        .child(code_col)
}
