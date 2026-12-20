use std::fs::{self, File};
use std::io::Read;
use std::ops::Range;
use std::path::{Path, PathBuf};

const MAX_CODE_PREVIEW_BYTES: u64 = 2 * 1024 * 1024;

use c4_model::{AccentTone, SourceLocation};
use rune::{Color, Curve, Easing, El, Span, Transition, col, el, row, text};
use rune_highlights::{HighlightSession, Lang};

use crate::components::{frosted_glass_surface, tactile_accent_button, tactile_neutral_button};
use crate::theme::{
    RADIUS_BADGE, RADIUS_ISLAND, RADIUS_SUBPANEL, StagePalette, accent_badge_text_color,
    accent_color, code_mono_font, palette, ui_font, with_alpha,
};

#[derive(Debug, Clone)]
pub struct SyntaxTokenRange {
    pub byte_range: Range<usize>,
    pub capture_name: String,
}

#[derive(Debug, Clone)]
pub struct CodePreviewLine {
    pub line_number: u32,
    pub content: String,
    pub is_highlighted: bool,
    pub tokens: Vec<SyntaxTokenRange>,
}

#[derive(Debug, Clone)]
pub struct LoadedCodePreview {
    pub location: SourceLocation,
    pub resolved_path: String,
    pub is_valid_file: bool,
    pub lines: Vec<CodePreviewLine>,
}

fn find_allowed_workspace_boundary(canonical_ws: &Path) -> PathBuf {
    let home_dir = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .and_then(|p| fs::canonicalize(&p).ok().or(Some(p)));
    let mut allowed = canonical_ws.to_path_buf();
    for anc in canonical_ws.ancestors().take(4) {
        if anc.parent().is_none() {
            break;
        }
        if home_dir.as_deref() == Some(anc) {
            break;
        }
        if anc.join(".git").exists()
            || anc.join("Cargo.toml").exists()
            || anc.join("package.json").exists()
            || anc.join("go.mod").exists()
            || anc.join("pyproject.toml").exists()
        {
            allowed = anc.to_path_buf();
        }
    }
    allowed
}

pub fn resolve_bounded_source_path(workspace_root: &Path, raw_path: &str) -> Result<PathBuf, String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || trimmed.contains('\0') {
        return Err("invalid source path".to_string());
    }
    let candidate = Path::new(trimmed);
    if candidate.is_absolute() {
        return Err("absolute source paths are blocked outside workspace".to_string());
    }
    let canonical_ws = fs::canonicalize(workspace_root)
        .map_err(|err| format!("invalid workspace root: {err}"))?;
    let allowed_root = find_allowed_workspace_boundary(&canonical_ws);

    for ancestor in canonical_ws.ancestors().take(4) {
        let joined = ancestor.join(candidate);
        if !joined.exists() {
            continue;
        }
        let canonical_target = fs::canonicalize(&joined)
            .map_err(|err| format!("failed to resolve {}: {err}", joined.display()))?;
        if !canonical_target.starts_with(&allowed_root) {
            return Err("source path escapes workspace boundary".to_string());
        }
        let meta = fs::metadata(&canonical_target)
            .map_err(|err| format!("failed to stat {}: {err}", canonical_target.display()))?;
        if !meta.is_file() {
            return Err("source path is not a regular file".to_string());
        }
        if meta.len() > MAX_CODE_PREVIEW_BYTES {
            return Err(format!(
                "source file exceeds {} byte preview limit",
                MAX_CODE_PREVIEW_BYTES
            ));
        }
        return Ok(canonical_target);
    }

    Err(format!("source file '{}' not found inside workspace", trimmed))
}

pub fn resolve_source_path(workspace_root: &Path, raw_path: &str) -> PathBuf {
    resolve_bounded_source_path(workspace_root, raw_path)
        .unwrap_or_else(|_| workspace_root.join(raw_path))
}

pub fn load_code_preview(workspace_root: &Path, location: &SourceLocation) -> LoadedCodePreview {
    let full_path = match resolve_bounded_source_path(workspace_root, &location.path) {
        Ok(p) => p,
        Err(reason) => {
            return LoadedCodePreview {
                location: location.clone(),
                resolved_path: location.path.clone(),
                is_valid_file: false,
                lines: vec![CodePreviewLine {
                    line_number: location.start_line,
                    content: format!("Unable to open {}: {reason}", location.path),
                    is_highlighted: true,
                    tokens: Vec::new(),
                }],
            };
        }
    };

    let raw = match File::open(&full_path).and_then(|file| {
        let mut buf = String::new();
        file.take(MAX_CODE_PREVIEW_BYTES).read_to_string(&mut buf)?;
        Ok(buf)
    }) {
        Ok(content) => content,
        Err(err) => {
            return LoadedCodePreview {
                location: location.clone(),
                resolved_path: full_path.display().to_string(),
                is_valid_file: false,
                lines: vec![CodePreviewLine {
                    line_number: location.start_line,
                    content: format!("Unable to read {}: {err}", full_path.display()),
                    is_highlighted: true,
                    tokens: Vec::new(),
                }],
            };
        }
    };

    let normalized = raw
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', "    ");

    let all_lines: Vec<&str> = normalized.split('\n').collect();
    let total_lines = if normalized.is_empty() {
        0
    } else if all_lines.last().is_some_and(|l| l.is_empty()) && all_lines.len() > 1 {
        all_lines.len() - 1
    } else {
        all_lines.len()
    };

    if total_lines == 0 {
        return LoadedCodePreview {
            location: location.clone(),
            resolved_path: full_path.display().to_string(),
            is_valid_file: true,
            lines: vec![CodePreviewLine {
                line_number: 1,
                content: "(Empty source file)".to_string(),
                is_highlighted: true,
                tokens: Vec::new(),
            }],
        };
    }

    let raw_start = location.start_line.max(1);
    let raw_end = location
        .end_line
        .unwrap_or_else(|| raw_start.saturating_add(4));
    let target_start = raw_start.min(raw_end);
    let target_end = raw_start.max(raw_end);

    let (window_start, window_end) = if (target_start as usize) > total_lines {
        (total_lines.saturating_sub(19).max(1), total_lines)
    } else {
        let ws = (target_start.saturating_sub(5).max(1)) as usize;
        let we = (target_end as usize).saturating_add(40).min(total_lines);
        (ws, we)
    };

    let lang = full_path
        .extension()
        .and_then(|e| e.to_str())
        .and_then(Lang::from_name)
        .unwrap_or(Lang::AUTO);
    let mut session = HighlightSession::new(lang, &normalized);
    session.flush_through(window_end);

    let mut lines = Vec::with_capacity(window_end.saturating_sub(window_start) + 1);
    let mut raw_tokens = Vec::new();
    for line_idx in (window_start.saturating_sub(1))..window_end {
        let line_no = (line_idx + 1) as u32;
        raw_tokens.clear();
        let _ = session.line_tokens_into(line_idx, &mut raw_tokens);
        let line_str = all_lines[line_idx];
        let line_bytes = line_str.len();
        let tokens = raw_tokens
            .iter()
            .filter_map(|(range, tok)| {
                let start = range.start.min(line_bytes);
                let end = range.end.min(line_bytes);
                if start < end && line_str.is_char_boundary(start) && line_str.is_char_boundary(end)
                {
                    Some(SyntaxTokenRange {
                        byte_range: start..end,
                        capture_name: tok.name().to_string(),
                    })
                } else {
                    None
                }
            })
            .collect();
        let in_requested_range = line_no >= target_start && line_no <= target_end;
        let clamped_tail = (target_start as usize) > total_lines && line_idx + 1 == total_lines;
        lines.push(CodePreviewLine {
            line_number: line_no,
            content: line_str.to_string(),
            is_highlighted: in_requested_range || clamped_tail,
            tokens,
        });
    }

    LoadedCodePreview {
        location: location.clone(),
        resolved_path: full_path.display().to_string(),
        is_valid_file: true,
        lines,
    }
}

fn syntax_token_color(capture: &str, pal: &StagePalette) -> Color {
    if capture.starts_with("keyword") || capture.starts_with("storage") {
        accent_badge_text_color(AccentTone::Violet)
    } else if capture.starts_with("string") {
        accent_badge_text_color(AccentTone::Emerald)
    } else if capture.starts_with("comment") {
        pal.text_muted
    } else if capture.starts_with("type") || capture.starts_with("constructor") {
        accent_badge_text_color(AccentTone::Amber)
    } else if capture.starts_with("function") || capture.starts_with("method") {
        accent_badge_text_color(AccentTone::Blue)
    } else if capture.starts_with("number")
        || capture.starts_with("constant")
        || capture.starts_with("boolean")
    {
        accent_badge_text_color(AccentTone::Rose)
    } else if capture.starts_with("attribute") || capture.starts_with("macro") {
        accent_badge_text_color(AccentTone::Cyan)
    } else if capture.starts_with("operator") || capture.starts_with("punctuation") {
        pal.text_secondary
    } else {
        pal.text_primary
    }
}

pub fn render_code_drawer<S: 'static>(
    preview: &LoadedCodePreview,
    modal_width: f32,
    max_body_height: f32,
    on_close: impl Fn(&mut S) + 'static,
    on_open_editor: impl Fn(&mut S) + 'static,
) -> El {
    let pal = palette();
    let title_group = row()
        .items_center()
        .gap(8.0)
        .shrink()
        .min_w(0.0)
        .child(
            el().px(6.5)
                .py(2.5)
                .radius(RADIUS_BADGE)
                .continuous_corners()
                .fill(with_alpha(accent_color(AccentTone::Emerald), 0.18))
                .border(1.0, with_alpha(accent_color(AccentTone::Emerald), 0.42))
                .child(
                    text("C4 Code")
                        .font(ui_font(10.5, 620.0))
                        .color(accent_badge_text_color(AccentTone::Emerald)),
                ),
        )
        .child(
            text(preview.location.display_compact())
                .shrink()
                .min_w(0.0)
                .truncate()
                .font(code_mono_font(12.0, 560.0))
                .color(pal.text_primary),
        );

    let actions = row()
        .items_center()
        .gap(6.0)
        .child(
            tactile_accent_button("code-open-btn", &pal, accent_color(AccentTone::Cyan), true)
                .on_press(on_open_editor)
                .child(
                    text("Open in Editor (o)")
                        .font(ui_font(11.0, 560.0))
                        .color(pal.text_primary),
                ),
        )
        .child(
            tactile_neutral_button("code-close-btn", &pal)
                .on_press(on_close)
                .child(
                    text("✕ Esc")
                        .font(ui_font(11.0, 520.0))
                        .color(pal.text_secondary),
                ),
        );

    let header = row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(12.0)
        .child(title_group)
        .child(actions);

    let gutter_digits = preview
        .lines
        .last()
        .map(|l| l.line_number.to_string().len())
        .unwrap_or(4)
        .max(4);

    let mut code_rows = col().w_full().padding(8.0).gap(1.5);

    for line in &preview.lines {
        let spans: Vec<Span> = line
            .tokens
            .iter()
            .filter(|tok| {
                tok.byte_range.end <= line.content.len()
                    && line.content.is_char_boundary(tok.byte_range.start)
                    && line.content.is_char_boundary(tok.byte_range.end)
            })
            .map(|tok| {
                Span::new(tok.byte_range.start, tok.byte_range.end)
                    .color(syntax_token_color(&tok.capture_name, &pal))
            })
            .collect();

        let row_bg = if line.is_highlighted {
            with_alpha(accent_color(AccentTone::Blue), 0.16)
        } else {
            Color::TRANSPARENT
        };
        let gutter_bar_color = if line.is_highlighted {
            accent_color(AccentTone::Cyan)
        } else {
            Color::TRANSPARENT
        };

        let code_text = if line.content.is_empty() {
            text(" ").font(code_mono_font(11.5, 450.0))
        } else {
            text(line.content.clone())
                .font(code_mono_font(11.5, 450.0))
                .color(pal.text_primary)
                .spans(spans)
        };

        code_rows = code_rows.child(
            row()
                .key(format!("code-line-{}", line.line_number))
                .w_full()
                .items_center()
                .gap(10.0)
                .px(6.0)
                .py(1.5)
                .radius(4.0)
                .fill(row_bg)
                .child(el().w(2.5).h(15.0).radius(1.5).fill(gutter_bar_color))
                .child(
                    text(format!("{:>width$}", line.line_number, width = gutter_digits))
                        .font(code_mono_font(11.0, 450.0))
                        .color(if line.is_highlighted {
                            accent_badge_text_color(AccentTone::Cyan)
                        } else {
                            pal.text_muted
                        }),
                )
                .child(code_text),
        );
    }

    let scroll_box = el()
        .key("hud-code-scroll")
        .w_full()
        .max_h(max_body_height.max(140.0))
        .radius(RADIUS_SUBPANEL)
        .continuous_corners()
        .fill(pal.surface_inset)
        .border(1.0, pal.hairline_subtle)
        .scroll_xy()
        .child(code_rows);

    frosted_glass_surface(
        col()
            .key("hud-code-drawer")
            .w(modal_width)
            .padding(14.0)
            .gap(10.0),
        &pal,
        RADIUS_ISLAND,
    )
    .on_background_press(|_: &mut S| {})
    .transition(
        Transition::scale(0.96)
            .combined(Transition::offset(0.0, 8.0))
            .combined(Transition::opacity()),
    )
    .transition_motion(
        Curve::tween(0.18, Easing::EASE_OUT),
        Curve::tween(0.12, Easing::EASE_OUT),
    )
    .child(header)
    .child(scroll_box)
}
