use std::fs::{self, File};
use std::io::Read;
use std::ops::Range;
use std::path::{Path, PathBuf};

const MAX_CODE_PREVIEW_BYTES: u64 = 2 * 1024 * 1024;

use c4_model::{AccentTone, EntityKind, EntityPath, SourceLocation};
use rune::{Color, El, ScrollSpec, Span, Tx, col, el, row, text};
use rune_highlights::{HighlightSession, Lang};

use crate::components::{
    frosted_glass_surface, render_entity_kind_glyph, tactile_accent_button, tactile_neutral_button,
    uses_smooth_interaction_motion,
};
use crate::hud::truncate_text;
use crate::theme::{
    RADIUS_BADGE, RADIUS_ISLAND, RADIUS_SUBPANEL, StagePalette, accent_badge_text_color,
    accent_color, code_mono_font, entity_accent, entity_badge_ink, palette, ui_font,
    ui_tabular_font, with_alpha,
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
    pub total_file_lines: usize,
    pub window_start_line: u32,
    pub window_end_line: u32,
    pub focus_line_number: u32,
    pub lines: Vec<CodePreviewLine>,
}

#[derive(Debug, Clone)]
pub struct CodeCallChainHop {
    pub peer_path: EntityPath,
    pub peer_label: String,
    pub relation_label: String,
    pub protocol: Option<String>,
    pub has_code: bool,
    pub is_inbound: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CodeArchitectureContext {
    pub entity_path: Option<EntityPath>,
    pub entity_label: Option<String>,
    pub entity_kind: Option<EntityKind>,
    pub entity_tech: Option<String>,
    pub summary: Option<String>,
    pub callers: Vec<CodeCallChainHop>,
    pub callees: Vec<CodeCallChainHop>,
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
                total_file_lines: 1,
                window_start_line: location.start_line.max(1),
                window_end_line: location.start_line.max(1),
                focus_line_number: location.start_line.max(1),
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
                total_file_lines: 1,
                window_start_line: location.start_line.max(1),
                window_end_line: location.start_line.max(1),
                focus_line_number: location.start_line.max(1),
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
            total_file_lines: 0,
            window_start_line: 1,
            window_end_line: 1,
            focus_line_number: 1,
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

    let (window_start, window_end) = if total_lines <= 380 {
        (1, total_lines)
    } else if (target_start as usize) > total_lines {
        (total_lines.saturating_sub(120).max(1), total_lines)
    } else {
        let ws = (target_start.saturating_sub(90).max(1)) as usize;
        let we = (target_end as usize).saturating_add(190).min(total_lines);
        (ws, we)
    };
    let raw_focus = if target_end.saturating_sub(target_start) <= 16 {
        (target_start + target_end) / 2
    } else {
        target_start.saturating_add(5).min(target_end)
    };
    let focus_line_number = raw_focus.clamp(window_start as u32, window_end as u32);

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
        total_file_lines: total_lines,
        window_start_line: window_start as u32,
        window_end_line: window_end as u32,
        focus_line_number,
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

fn sanitize_key_segment(raw: &str) -> String {
    raw.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

fn render_hop_lane<S: 'static>(
    lane_label: &str,
    hops: &[CodeCallChainHop],
    key_prefix: &str,
    pal: &StagePalette,
    on_jump_entity: impl Fn(&mut S, EntityPath) + Clone + 'static,
) -> El {
    let mut chips = row()
        .key(format!("{key_prefix}-wrap"))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .flex_wrap()
        .items_center()
        .gap(5.0);
    for (idx, hop) in hops.iter().take(6).enumerate() {
        let arrow = if hop.is_inbound { "←" } else { "→" };
        let peer_short = truncate_text(&hop.peer_label, 22);
        let rel_short = truncate_text(&hop.relation_label, 18);
        let mut chip_text = if rel_short.is_empty() {
            format!("{arrow} {peer_short}")
        } else {
            format!("{arrow} {peer_short} · {rel_short}")
        };
        if let Some(ref proto) = hop.protocol
            && !proto.trim().is_empty()
        {
            chip_text.push_str(&format!(" [{proto}]"));
        }
        if hop.has_code {
            chip_text.push_str(" </>");
        }
        let chip_key = format!("{key_prefix}-{idx}");
        let target_path = hop.peer_path.clone();
        let jump_cb = on_jump_entity.clone();
        let tone = if hop.is_inbound {
            AccentTone::Cyan
        } else {
            AccentTone::Emerald
        };
        let btn = if hop.has_code {
            tactile_accent_button(chip_key, pal, accent_color(tone), false)
        } else {
            tactile_neutral_button(chip_key, pal)
        };
        let ink = if hop.has_code {
            accent_badge_text_color(tone)
        } else {
            pal.text_secondary
        };
        chips = chips.child(
            btn.min_h(22.0)
                .px(7.0)
                .py(2.0)
                .on_press(move |s: &mut S| jump_cb(s, target_path.clone()))
                .child(text(chip_text).font(ui_font(10.3, 550.0)).color(ink)),
        );
    }

    row()
        .w_full()
        .items_start()
        .gap(6.0)
        .child(
            text(lane_label)
                .w(44.0)
                .pt(4.0)
                .font(ui_font(10.0, 620.0))
                .color(pal.text_muted),
        )
        .child(chips)
}

#[allow(clippy::too_many_arguments)]
pub fn render_code_drawer<S: 'static>(
    preview: &LoadedCodePreview,
    arch: &CodeArchitectureContext,
    live_step_sync: bool,
    panel_width: f32,
    panel_height: f32,
    on_close: impl Fn(&mut S) + 'static,
    on_open_editor: impl Fn(&mut S) + 'static,
    on_jump_entity: impl Fn(&mut S, EntityPath) + Clone + 'static,
) -> El {
    let pal = palette();
    let header_accent = if live_step_sync {
        accent_color(AccentTone::Cyan)
    } else if let Some(kind) = arch.entity_kind {
        entity_accent(kind, None)
    } else {
        accent_color(AccentTone::Emerald)
    };
    let header_badge_ink = if live_step_sync {
        accent_badge_text_color(AccentTone::Cyan)
    } else if let Some(kind) = arch.entity_kind {
        entity_badge_ink(kind, None)
    } else {
        accent_badge_text_color(AccentTone::Emerald)
    };

    let badge_pill = if live_step_sync {
        row()
            .items_center()
            .gap(4.0)
            .px(6.5)
            .py(2.5)
            .radius(RADIUS_BADGE)
            .continuous_corners()
            .fill(with_alpha(header_accent, 0.18))
            .border(1.0, with_alpha(header_accent, 0.44))
            .child(
                text("LIVE STEP")
                    .font(ui_font(10.0, 650.0))
                    .color(header_badge_ink),
            )
    } else if let Some(kind) = arch.entity_kind {
        row()
            .items_center()
            .gap(4.5)
            .px(6.5)
            .py(2.5)
            .radius(RADIUS_BADGE)
            .continuous_corners()
            .fill(with_alpha(header_accent, 0.18))
            .border(1.0, with_alpha(header_accent, 0.42))
            .child(render_entity_kind_glyph(kind, header_badge_ink))
            .child(
                text(kind.badge_label())
                    .font(ui_font(10.0, 620.0))
                    .color(header_badge_ink),
            )
    } else {
        row()
            .items_center()
            .px(6.5)
            .py(2.5)
            .radius(RADIUS_BADGE)
            .continuous_corners()
            .fill(with_alpha(header_accent, 0.18))
            .border(1.0, with_alpha(header_accent, 0.42))
            .child(
                text("C4 Code")
                    .font(ui_font(10.0, 620.0))
                    .color(header_badge_ink),
            )
    };

    let title_text = arch
        .entity_label
        .clone()
        .unwrap_or_else(|| preview.location.short_file_display());
    let title_group = row()
        .items_center()
        .gap(7.0)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(badge_pill)
        .child(
            text(title_text)
                .shrink()
                .min_w(0.0)
                .truncate()
                .font(ui_font(13.2, 650.0))
                .color(pal.text_primary),
        );

    let actions = row()
        .items_center()
        .gap(5.0)
        .child(
            tactile_accent_button("code-open-btn", &pal, accent_color(AccentTone::Cyan), true)
                .min_h(25.0)
                .px(8.0)
                .py(2.5)
                .on_press(on_open_editor)
                .child(
                    text("Open Editor (o)")
                        .font(ui_font(10.6, 570.0))
                        .color(pal.text_primary),
                ),
        )
        .child(
            tactile_neutral_button("code-close-btn", &pal)
                .min_h(25.0)
                .px(7.5)
                .py(2.5)
                .on_press(on_close)
                .child(
                    text("✕ Esc")
                        .font(ui_font(10.6, 520.0))
                        .color(pal.text_secondary),
                ),
        );

    let header = row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(8.0)
        .child(title_group)
        .child(actions);

    let span_label = match preview.location.end_line {
        Some(end) if end > preview.location.start_line => {
            format!("L{}–{}", preview.location.start_line, end)
        }
        _ => format!("L{}", preview.location.start_line),
    };
    let mut meta_row = row()
        .w_full()
        .items_center()
        .gap(6.0)
        .child(
            text(preview.location.path.clone())
                .shrink()
                .min_w(0.0)
                .truncate_head()
                .font(code_mono_font(10.8, 520.0))
                .color(pal.text_secondary),
        )
        .child(
            el().px(5.5)
                .py(1.5)
                .radius(RADIUS_BADGE)
                .continuous_corners()
                .fill(with_alpha(accent_color(AccentTone::Cyan), 0.16))
                .border(1.0, with_alpha(accent_color(AccentTone::Cyan), 0.40))
                .child(
                    text(span_label)
                        .font(code_mono_font(10.2, 620.0))
                        .color(accent_badge_text_color(AccentTone::Cyan)),
                ),
        );
    if preview.total_file_lines > 0 {
        meta_row = meta_row.child(
            text(format!("{} lines", preview.total_file_lines))
                .font(ui_tabular_font(10.2, 480.0))
                .color(pal.text_muted),
        );
    }
    if let Some(ref tech) = arch.entity_tech
        && !tech.trim().is_empty()
    {
        meta_row = meta_row.child(
            el().px(5.5)
                .py(1.5)
                .radius(RADIUS_BADGE)
                .continuous_corners()
                .fill(pal.surface_inset)
                .border(1.0, pal.hairline_subtle)
                .child(
                    text(truncate_text(tech, 24))
                        .font(code_mono_font(10.0, 500.0))
                        .color(header_badge_ink),
                ),
        );
    }

    let gutter_digits = preview
        .lines
        .last()
        .map(|l| l.line_number.to_string().len())
        .unwrap_or(3)
        .max(3);

    let mut code_rows = col().w_full().py(6.0).px(4.0).gap(1.0);
    if preview.window_start_line > 1 {
        code_rows = code_rows.child(
            row().w_full().px(10.0).py(3.0).child(
                text(format!("⋯ lines 1–{} above (press o for full file)", preview.window_start_line - 1))
                    .font(code_mono_font(10.2, 460.0))
                    .color(pal.text_muted),
            ),
        );
    }

    for line in &preview.lines {
        let token_alpha = if line.is_highlighted { 1.0 } else { 0.78 };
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
                    .color(with_alpha(syntax_token_color(&tok.capture_name, &pal), token_alpha))
            })
            .collect();

        let row_bg = if line.is_highlighted {
            with_alpha(accent_color(AccentTone::Cyan), 0.13)
        } else {
            Color::TRANSPARENT
        };
        let gutter_bar_color = if line.is_highlighted {
            accent_color(AccentTone::Cyan)
        } else {
            Color::TRANSPARENT
        };
        let base_ink = if line.is_highlighted {
            pal.text_primary
        } else {
            with_alpha(pal.text_primary, 0.78)
        };

        let code_text = if line.content.is_empty() {
            text(" ")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .font(code_mono_font(11.3, 460.0))
        } else {
            text(line.content.clone())
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .wrap_anywhere()
                .font(code_mono_font(11.3, 460.0))
                .color(base_ink)
                .spans(spans)
        };

        code_rows = code_rows.child(
            row()
                .key(format!("code-line-{}", line.line_number))
                .w_full()
                .items_start()
                .gap(8.0)
                .px(6.0)
                .py(2.0)
                .radius(4.0)
                .fill(row_bg)
                .child(el().w(2.5).h(15.0).radius(1.5).fill(gutter_bar_color))
                .child(
                    text(format!("{:>width$}", line.line_number, width = gutter_digits))
                        .font(code_mono_font(
                            10.8,
                            if line.is_highlighted { 610.0 } else { 440.0 },
                        ))
                        .color(if line.is_highlighted {
                            accent_badge_text_color(AccentTone::Cyan)
                        } else {
                            pal.text_muted
                        }),
                )
                .child(code_text),
        );
    }

    if (preview.window_end_line as usize) < preview.total_file_lines {
        code_rows = code_rows.child(
            row().w_full().px(10.0).py(3.0).child(
                text(format!(
                    "⋯ lines {}–{} below (press o for full file)",
                    preview.window_end_line + 1,
                    preview.total_file_lines
                ))
                .font(code_mono_font(10.2, 460.0))
                .color(pal.text_muted),
            ),
        );
    }

    let scroll_key = format!(
        "hud-code-scroll-{}-{}-{}",
        sanitize_key_segment(
            arch.entity_path
                .as_ref()
                .map(|p| p.as_str())
                .unwrap_or("src")
        ),
        sanitize_key_segment(&preview.location.path),
        preview.focus_line_number
    );
    let focus_key = format!("code-line-{}", preview.focus_line_number);
    let mount_scroll_key = scroll_key.clone();
    let mount_focus_key = focus_key;
    let scroll_box = col()
        .key(scroll_key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .radius(RADIUS_SUBPANEL)
        .continuous_corners()
        .fill(pal.surface_inset)
        .border(1.0, pal.hairline_subtle)
        .scroll(ScrollSpec::default())
        .scroll_margin(32.0)
        .on_mount(move |_: &mut S, tx: &mut Tx| {
            tx.live_only();
            tx.scroll_center_in_instant(mount_scroll_key.clone(), mount_focus_key.clone());
        })
        .child(code_rows);

    let mut panel = frosted_glass_surface(
        col()
            .key("hud-code-drawer")
            .w(panel_width)
            .h(panel_height)
            .padding(12.0)
            .gap(8.0),
        &pal,
        RADIUS_ISLAND,
    )
    .fill(with_alpha(pal.surface, 0.97))
    .border(1.2, with_alpha(header_accent, 0.42))
    .on_background_press(|_: &mut S| {})
    .child(header)
    .child(meta_row);

    if let Some(ref summary) = arch.summary
        && !summary.trim().is_empty()
    {
        panel = panel.child(
            text(summary.clone())
                .w_full()
                .max_lines(2)
                .font(ui_font(11.3, 460.0))
                .color(pal.text_secondary),
        );
    }

    if !arch.callers.is_empty() || !arch.callees.is_empty() {
        let mut chain_box = col()
            .key("hud-code-call-chain")
            .w_full()
            .px(8.0)
            .py(6.0)
            .gap(4.5)
            .radius(RADIUS_SUBPANEL)
            .continuous_corners()
            .fill(pal.surface_inset)
            .border(1.0, pal.hairline_subtle);
        if !arch.callers.is_empty() {
            chain_box = chain_box.child(render_hop_lane(
                "Callers",
                &arch.callers,
                "code-hop-in",
                &pal,
                on_jump_entity.clone(),
            ));
        }
        if !arch.callees.is_empty() {
            chain_box = chain_box.child(render_hop_lane(
                "Calls",
                &arch.callees,
                "code-hop-out",
                &pal,
                on_jump_entity,
            ));
        }
        panel = panel.child(chain_box);
    }

    panel = panel.child(scroll_box);
    if !uses_smooth_interaction_motion() {
        panel = panel.instant_changes();
    }
    panel
}
