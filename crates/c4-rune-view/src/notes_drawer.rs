use c4_model::AccentTone;
use c4_portal_choreography::RenderSceneSnapshot;
use rune::{Curve, Easing, El, Transition, col, el, row, text};

use crate::StageViewState;
use crate::components::{frosted_glass_surface, tactile_neutral_button};
use crate::theme::{
    RADIUS_BADGE, RADIUS_ISLAND, RADIUS_SUBPANEL, accent_badge_text_color, accent_color,
    blend_color, code_mono_font, entity_accent, palette, ui_font, with_alpha,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedDeepDiveNote {
    pub scope_badge: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub body: String,
    pub has_explicit_notes: bool,
    pub accent: AccentTone,
}

pub fn has_explicit_active_notes(snapshot: &RenderSceneSnapshot) -> bool {
    if let Some(ref sel) = snapshot.selected_node
        && let Some(node) = snapshot
            .nodes
            .iter()
            .find(|n| !n.is_ghost && &n.entity.path == sel)
    {
        return node
            .entity
            .notes
            .as_ref()
            .is_some_and(|n| !n.trim().is_empty());
    }
    if snapshot.flow_active
        && let Some(ref narrative) = snapshot.narrative
    {
        return narrative
            .notes
            .as_ref()
            .is_some_and(|n| !n.trim().is_empty());
    }
    snapshot
        .workspace_notes
        .as_ref()
        .is_some_and(|n| !n.trim().is_empty())
}

pub fn resolve_active_notes(snapshot: &RenderSceneSnapshot) -> ResolvedDeepDiveNote {
    if let Some(ref sel) = snapshot.selected_node
        && let Some(node) = snapshot
            .nodes
            .iter()
            .find(|n| !n.is_ghost && &n.entity.path == sel)
    {
        let explicit = node
            .entity
            .notes
            .as_ref()
            .map(|n| n.trim())
            .filter(|n| !n.is_empty());
        let body = if let Some(text_body) = explicit {
            text_body.to_string()
        } else {
            let mut lines = Vec::new();
            lines.push("## Architecture Role".to_string());
            if let Some(ref desc) = node.entity.description {
                lines.push(desc.clone());
            } else {
                lines.push(format!(
                    "{} ({}) at path {}.",
                    node.entity.label,
                    node.entity.kind.badge_label(),
                    node.entity.path.as_str()
                ));
            }
            if let Some(ref tech) = node.entity.tech {
                lines.push(format!("- Stack: {tech}"));
            }
            if let Some(ref src) = node.entity.source {
                lines.push(format!("- Linked code: {}", src.display_compact()));
            } else {
                lines.push("- Linked code: not linked yet (use /vis-build to scaffold)".to_string());
            }
            if !snapshot.selected_relationships.is_empty() {
                lines.push(String::new());
                lines.push("## Connections".to_string());
                for rel in &snapshot.selected_relationships {
                    let arrow = if rel.is_outbound { "->" } else { "<-" };
                    let proto = rel
                        .protocol
                        .as_deref()
                        .map(|p| format!(" [{p}]"))
                        .unwrap_or_default();
                    lines.push(format!("- {arrow} {}: {}{proto}", rel.peer_label, rel.label));
                }
            }
            if !node.entity.todos.is_empty() {
                lines.push(String::new());
                lines.push("## Open Decisions & Todos".to_string());
                for todo in &node.entity.todos {
                    lines.push(format!("- {todo}"));
                }
            }
            lines.join("\n")
        };

        let subtitle = Some(match node.entity.tech.as_deref() {
            Some(tech) => format!("{} · {tech}", node.entity.path.as_str()),
            None => node.entity.path.as_str().to_string(),
        });
        let accent = node.runtime_accent.unwrap_or(AccentTone::Cyan);
        let _ = entity_accent(node.entity.kind, node.runtime_accent);
        return ResolvedDeepDiveNote {
            scope_badge: if explicit.is_some() {
                format!("Deep Dive · {}", node.entity.kind.badge_label())
            } else {
                format!("Contract · {}", node.entity.kind.badge_label())
            },
            title: node.entity.label.clone(),
            subtitle,
            body,
            has_explicit_notes: explicit.is_some(),
            accent,
        };
    }

    if snapshot.flow_active
        && let Some(ref narrative) = snapshot.narrative
    {
        let explicit = narrative
            .notes
            .as_ref()
            .map(|n| n.trim())
            .filter(|n| !n.is_empty());
        let body = if let Some(text_body) = explicit {
            text_body.to_string()
        } else {
            let mut lines = Vec::new();
            lines.push("## Step Explanation".to_string());
            if let Some(ref explain) = narrative.explain {
                lines.push(explain.clone());
            }
            for group in &narrative.inspect_groups {
                lines.push(String::new());
                lines.push(format!("## {}", group.title));
                for (k, v) in &group.entries {
                    lines.push(format!("- {k}: {v}"));
                }
            }
            lines.join("\n")
        };
        return ResolvedDeepDiveNote {
            scope_badge: format!(
                "Step {}/{}",
                narrative.step_index + 1,
                narrative.total_steps
            ),
            title: narrative.step_title.clone(),
            subtitle: Some(narrative.flow_title.clone()),
            body,
            has_explicit_notes: explicit.is_some(),
            accent: AccentTone::Cyan,
        };
    }

    let explicit = snapshot
        .workspace_notes
        .as_ref()
        .map(|n| n.trim())
        .filter(|n| !n.is_empty());
    let body = if let Some(text_body) = explicit {
        text_body.to_string()
    } else {
        let mut lines = Vec::new();
        lines.push("## Workspace Overview".to_string());
        lines.push(format!(
            "- Mode: {} (press m to switch between C4 Architect, Deep Learn, and Code Build)",
            snapshot.workspace_purpose.display_title()
        ));
        let visible_count = snapshot.nodes.iter().filter(|n| !n.is_ghost).count();
        lines.push(format!("- Visible entities in current scope: {visible_count}"));
        if !snapshot.available_flows.is_empty() {
            lines.push(String::new());
            lines.push("## Available Flows".to_string());
            for flow in &snapshot.available_flows {
                lines.push(format!("- {} ({} steps)", flow.title, flow.step_count));
            }
        }
        lines.push(String::new());
        lines.push("## Keyboard Shortcuts".to_string());
        lines.push("- / or g: Open diagram switcher (type to filter, Tab switches Project / Library)".to_string());
        lines.push("- f: Open flow animation picker · Space: Auto-play · ←/→: Step".to_string());
        lines.push("- Enter: Zoom into card or inspect linked C4 code · e: Toggle Deep Dive notes".to_string());
        lines.join("\n")
    };

    ResolvedDeepDiveNote {
        scope_badge: format!("Deep Dive · {}", snapshot.workspace_purpose.display_title()),
        title: snapshot.workspace_title.clone(),
        subtitle: Some("Add `notes \"...\"` in .vision or .c4stage to author custom deep dives".to_string()),
        body,
        has_explicit_notes: explicit.is_some(),
        accent: snapshot.workspace_purpose.accent(),
    }
}

pub fn render_notes_drawer(
    note: &ResolvedDeepDiveNote,
    modal_width: f32,
    max_body_height: f32,
) -> El {
    let pal = palette();
    let badge_accent = accent_color(note.accent);
    let badge_ink = accent_badge_text_color(note.accent);
    let readable_body = blend_color(pal.text_primary, pal.text_secondary, 0.18, 1.0);

    let mut header_left = col()
        .gap(4.0)
        .shrink()
        .min_w(0.0)
        .child(
            row()
                .items_center()
                .gap(7.0)
                .child(
                    el().px(7.0)
                        .py(2.0)
                        .radius(RADIUS_BADGE)
                        .continuous_corners()
                        .fill(with_alpha(badge_accent, 0.18))
                        .border(1.0, with_alpha(badge_accent, 0.42))
                        .child(
                            text(note.scope_badge.clone())
                                .font(ui_font(10.4, 620.0))
                                .color(badge_ink),
                        ),
                )
                .child(
                    text(note.title.clone())
                        .shrink()
                        .min_w(0.0)
                        .truncate()
                        .font(ui_font(14.5, 640.0))
                        .color(pal.text_primary),
                ),
        );

    if let Some(ref sub) = note.subtitle {
        header_left = header_left.child(
            text(sub.clone())
                .w_full()
                .truncate()
                .font(code_mono_font(10.6, 480.0))
                .color(pal.text_muted),
        );
    }

    let header = row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(12.0)
        .child(header_left)
        .child(
            tactile_neutral_button("notes-close-btn", &pal)
                .on_press(|s: &mut StageViewState| {
                    s.show_notes_drawer = false;
                })
                .child(
                    text("✕ Esc")
                        .font(ui_font(10.8, 520.0))
                        .color(pal.text_secondary),
                ),
        );

    let inner_w = (modal_width - 30.0).max(220.0);
    let content_w = (inner_w - 28.0).max(180.0);
    let bullet_text_w = (content_w - 14.0).max(160.0);

    let mut body_col = col().w(inner_w).padding(14.0).gap(7.0);
    for raw_line in note.body.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            body_col = body_col.child(el().h(4.0));
        } else if let Some(heading) = trimmed
            .strip_prefix("## ")
            .or_else(|| trimmed.strip_prefix("# "))
        {
            body_col = body_col.child(
                text(heading.to_string())
                    .w(content_w)
                    .wrap()
                    .font(ui_font(12.8, 650.0))
                    .color(badge_ink),
            );
        } else if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("• "))
        {
            body_col = body_col.child(
                row()
                    .w(content_w)
                    .gap(8.0)
                    .child(
                        el().mt(7.0)
                            .size(5.0, 5.0)
                            .radius(3.0)
                            .fill(badge_accent),
                    )
                    .child(
                        text(item.to_string())
                            .w(bullet_text_w)
                            .wrap()
                            .font(ui_font(12.6, 460.0).lh(19.0))
                            .color(readable_body),
                    ),
            );
        } else {
            body_col = body_col.child(
                text(trimmed.to_string())
                    .w(content_w)
                    .wrap()
                    .font(ui_font(12.8, 460.0).lh(19.4))
                    .color(readable_body),
            );
        }
    }

    let scroll_box = el()
        .key("hud-notes-scroll")
        .w_full()
        .max_h(max_body_height.max(160.0))
        .radius(RADIUS_SUBPANEL)
        .continuous_corners()
        .fill(pal.surface_inset)
        .border(1.0, pal.hairline_subtle)
        .scroll(rune::ScrollSpec::default())
        .child(body_col);

    let footer = text("e Toggle Deep Dive · Click any card for entity notes · Esc Close")
        .font(ui_font(10.3, 460.0))
        .color(pal.text_muted);

    frosted_glass_surface(
        col()
            .key("hud-notes-drawer")
            .w(modal_width)
            .padding(14.0)
            .gap(10.0),
        &pal,
        RADIUS_ISLAND,
    )
    .on_background_press(|_: &mut StageViewState| {})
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
    .child(footer)
}
