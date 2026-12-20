use c4_model::{AccentTone, EntityKind, EntityLevel, WorkspacePurpose};
use c4_portal_choreography::{DirectorCommand, RenderSceneSnapshot};
use rune::{Curve, Easing, El, Transition, col, el, row, text};

use crate::StageViewState;
use crate::components::{
    frosted_hud_panel, frosted_island_row, render_entity_kind_glyph, tactile_accent_button,
    tactile_neutral_button,
};
use crate::notes_drawer::has_explicit_active_notes;
use crate::theme::{
    RADIUS_BADGE, RADIUS_CONTROL, RADIUS_ISLAND, RADIUS_SUBPANEL, accent_badge_text_color,
    accent_color, blend_color, code_mono_font, entity_accent, entity_badge_ink, palette, ui_font,
    ui_tabular_font, with_alpha,
};

pub const TOP_BAR_HEIGHT: f32 = 44.0;
pub const EXPLORE_BAR_HEIGHT: f32 = 46.0;
pub const SELECTED_INSPECTOR_HEIGHT: f32 = 118.0;
pub const FLOW_SCRUBBER_HEIGHT: f32 = 46.0;
pub const FLOW_STORY_HEIGHT: f32 = 166.0;

pub fn format_child_inventory(level: EntityLevel, child_count: usize) -> String {
    let (singular, plural) = match level {
        EntityLevel::Root => ("container", "containers"),
        EntityLevel::Container => ("component", "components"),
        _ => ("item", "items"),
    };
    if child_count == 1 {
        format!("1 {singular}")
    } else {
        format!("{child_count} {plural}")
    }
}

pub fn format_flow_pill_label(title: &str, max_chars: usize, step_count: usize) -> String {
    let truncated = truncate_text(title, max_chars);
    let lower = title.to_ascii_lowercase();
    if lower.contains("step") || lower.contains("frame") {
        format!("▶ {truncated}")
    } else {
        let noun = if step_count == 1 { "step" } else { "steps" };
        format!("▶ {truncated} · {step_count} {noun}")
    }
}

pub fn truncate_text(raw: &str, max_chars: usize) -> String {
    let mut chars = raw.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

pub fn compute_stable_baseline_bottom_inset(
    state: &StageViewState,
    snapshot: &RenderSceneSnapshot,
) -> f32 {
    if snapshot.flow_active && state.show_explain_card && snapshot.narrative.is_some() {
        FLOW_STORY_HEIGHT + FLOW_SCRUBBER_HEIGHT + 22.0
    } else {
        42.0
    }
}

pub fn compute_bottom_dock_height(state: &StageViewState, snapshot: &RenderSceneSnapshot) -> f32 {
    let has_visible_selected = snapshot.selected_node.as_ref().is_some_and(|sel| {
        snapshot
            .nodes
            .iter()
            .any(|n| !n.is_ghost && &n.entity.path == sel)
    });
    if snapshot.flow_active {
        if state.show_explain_card && snapshot.narrative.is_some() {
            FLOW_STORY_HEIGHT + FLOW_SCRUBBER_HEIGHT + 21.0
        } else {
            FLOW_SCRUBBER_HEIGHT + 14.0
        }
    } else if has_visible_selected {
        SELECTED_INSPECTOR_HEIGHT + 16.0
    } else {
        EXPLORE_BAR_HEIGHT + 12.0
    }
}

pub fn render_top_bar(state: &StageViewState, snapshot: &RenderSceneSnapshot, vw: f32) -> El {
    let pal = palette();
    let compact = vw < 860.0;
    let stress_extra = if state.stress_mode_active { 58.0 } else { 0.0 };
    let base_right_reserved = if compact { 210.0 } else { 286.0 };
    let right_reserved = base_right_reserved + stress_extra;
    let left_max_w = (vw - right_reserved - 32.0).max(160.0);

    let purpose = snapshot.workspace_purpose;
    let purpose_accent = accent_color(purpose.accent());
    let purpose_ink = accent_badge_text_color(purpose.accent());

    let mut left_island = frosted_island_row("hud-top-left-island", &pal)
        .max_w(left_max_w)
        .h(38.0)
        .px(8.0)
        .items_center()
        .gap(7.0)
        .child(
            tactile_accent_button("btn-purpose-mode", &pal, purpose_accent, true)
                .min_h(26.0)
                .px(8.0)
                .py(3.0)
                .on_press(|s: &mut StageViewState| s.cycle_purpose())
                .child(
                    text(purpose.badge_label())
                        .font(ui_font(10.6, 650.0))
                        .color(purpose_ink),
                ),
        )
        .child(
            tactile_neutral_button("hud-workspace-title-btn", &pal)
                .min_h(26.0)
                .px(8.5)
                .py(3.0)
                .on_press(|s: &mut StageViewState| s.toggle_catalog_drawer())
                .child(
                    text(format!("{} ▾", snapshot.workspace_title))
                        .max_w(if compact { 145.0 } else { 255.0 })
                        .truncate()
                        .font(ui_font(12.2, 610.0))
                        .color(pal.text_primary),
                ),
        );

    if snapshot.active_scope.is_some() {
        left_island = left_island.child(
            tactile_accent_button(
                "btn-ascend-up",
                &pal,
                accent_color(AccentTone::Blue),
                true,
            )
            .min_h(26.0)
            .px(8.0)
            .py(3.0)
            .on_press(|s: &mut StageViewState| {
                s.director.handle_command(DirectorCommand::AscendOne);
                s.code_preview = None;
            })
            .child(
                text("↑ Up")
                    .font(ui_font(11.0, 580.0))
                    .color(pal.text_primary),
            ),
        );
    }

    let mut crumbs_row = row().items_center().gap(4.0);
    for (idx, crumb) in snapshot.breadcrumbs.iter().enumerate() {
        if idx > 0 {
            crumbs_row = crumbs_row.child(
                text("›")
                    .font(ui_font(11.5, 500.0))
                    .color(pal.text_muted),
            );
        }
        let target_scope = crumb.scope.clone();
        let is_last = idx + 1 == snapshot.breadcrumbs.len();
        let level_prefix = match idx {
            0 => "C1 ",
            1 => "C2 ",
            2 => "C3 ",
            3 => "C4 ",
            _ => "",
        };
        let label_str = format!("{level_prefix}{}", crumb.label);
        let mut pill = if is_last {
            tactile_accent_button(
                format!("crumb-{idx}"),
                &pal,
                accent_color(AccentTone::Blue),
                true,
            )
        } else {
            tactile_neutral_button(format!("crumb-{idx}"), &pal)
        };
        if is_last && snapshot.scope_arrival_glow > 0.02 {
            let glow = snapshot.scope_arrival_glow.clamp(0.0, 1.0);
            pill = pill
                .border(
                    1.5,
                    with_alpha(pal.edge_highlight, (0.55 + 0.45 * glow).min(1.0)),
                )
                .shadow(0.0, 12.0, with_alpha(pal.edge_highlight, 0.35 * glow));
        }
        crumbs_row = crumbs_row.child(
            pill.min_h(26.0)
                .px(7.5)
                .py(3.0)
                .on_press(move |s: &mut StageViewState| {
                    s.director
                        .handle_command(DirectorCommand::AscendTo(target_scope.clone()));
                    s.code_preview = None;
                })
                .child(
                    text(label_str)
                        .max_w(if compact { 110.0 } else { 170.0 })
                        .truncate()
                        .font(ui_font(11.0, if is_last { 580.0 } else { 470.0 }))
                        .color(if is_last {
                            pal.text_primary
                        } else {
                            pal.text_secondary
                        }),
                ),
        );
    }
    let crumbs_viewport = row()
        .key("topbar-crumbs-scroll")
        .items_center()
        .shrink()
        .min_w(0.0)
        .scroll_x()
        .scroll_x_wheel(true)
        .scroll_edge_fade(10.0)
        .child(crumbs_row);
    left_island = left_island.child(crumbs_viewport);

    let zoom_pct = (snapshot.camera_zoom * 100.0).round() as i32;
    let notes_emphasized = state.show_notes_drawer
        || has_explicit_active_notes(snapshot)
        || snapshot.workspace_purpose == WorkspacePurpose::Learn;
    let notes_btn = if notes_emphasized {
        tactile_accent_button(
            "btn-notes-drawer",
            &pal,
            accent_color(AccentTone::Cyan),
            state.show_notes_drawer,
        )
    } else {
        tactile_neutral_button("btn-notes-drawer", &pal)
    };

    let mut right_island = frosted_island_row("hud-top-right-island", &pal)
        .h(38.0)
        .px(7.0)
        .items_center()
        .gap(4.5);

    right_island = right_island
        .child(
            tactile_neutral_button("btn-zoom-out", &pal)
                .min_h(26.0)
                .w(26.0)
                .px(0.0)
                .py(0.0)
                .on_press(|s: &mut StageViewState| {
                    let center = c4_layout::Point::new(s.viewport.0 * 0.5, s.viewport.1 * 0.5);
                    s.director.handle_command(DirectorCommand::ZoomAround {
                        factor: 0.82,
                        cursor_screen: center,
                    });
                })
                .child(
                    text("−")
                        .font(ui_font(12.5, 600.0))
                        .color(pal.text_primary),
                ),
        )
        .child(
            tactile_neutral_button("btn-zoom-fit", &pal)
                .min_h(26.0)
                .w(48.0)
                .px(0.0)
                .py(0.0)
                .on_press(|s: &mut StageViewState| {
                    s.director.handle_command(DirectorCommand::FitViewport);
                })
                .child(
                    text(format!("{zoom_pct}%"))
                        .font(ui_tabular_font(10.8, 540.0))
                        .color(pal.text_secondary),
                ),
        )
        .child(
            tactile_neutral_button("btn-zoom-in", &pal)
                .min_h(26.0)
                .w(26.0)
                .px(0.0)
                .py(0.0)
                .on_press(|s: &mut StageViewState| {
                    let center = c4_layout::Point::new(s.viewport.0 * 0.5, s.viewport.1 * 0.5);
                    s.director.handle_command(DirectorCommand::ZoomAround {
                        factor: 1.22,
                        cursor_screen: center,
                    });
                })
                .child(
                    text("+")
                        .font(ui_font(12.5, 600.0))
                        .color(pal.text_primary),
                ),
        )
        .child(
            notes_btn
                .min_h(26.0)
                .px(if compact { 7.0 } else { 8.5 })
                .py(3.0)
                .on_press(|s: &mut StageViewState| s.toggle_notes_drawer())
                .child(
                    text(if compact { "Notes" } else { "Notes (e)" })
                        .font(ui_font(10.4, 570.0))
                        .color(if state.show_notes_drawer {
                            pal.text_primary
                        } else if notes_emphasized {
                            accent_badge_text_color(AccentTone::Cyan)
                        } else {
                            pal.text_secondary
                        }),
                ),
        )
        .child(
            tactile_accent_button(
                "btn-theme-picker",
                &pal,
                accent_color(AccentTone::Violet),
                state.show_theme_picker,
            )
            .min_h(26.0)
            .px(if compact { 7.0 } else { 8.0 })
            .py(3.0)
            .on_press(|s: &mut StageViewState| s.toggle_theme_picker())
            .child(
                el().size(9.0, 9.0)
                    .radius(5.0)
                    .fill(accent_color(AccentTone::Cyan))
                    .border(1.0, accent_badge_text_color(AccentTone::Violet)),
            )
            .child(
                text(if compact { "" } else { "Theme" })
                    .font(ui_font(10.4, 560.0))
                    .color(if state.show_theme_picker {
                        pal.text_primary
                    } else {
                        accent_badge_text_color(AccentTone::Violet)
                    }),
            ),
        );

    if state.stress_mode_active {
        right_island = right_island.child(
            tactile_accent_button(
                "btn-stress-toggle",
                &pal,
                accent_color(AccentTone::Amber),
                true,
            )
            .min_h(26.0)
            .px(7.5)
            .py(3.0)
            .on_press(|s: &mut StageViewState| s.toggle_stress_mode())
            .child(
                text("Stress")
                    .font(ui_font(10.5, 600.0))
                    .color(accent_badge_text_color(AccentTone::Amber)),
            ),
        );
    }

    row()
        .key("hud-topbar")
        .w(vw)
        .px(12.0)
        .pt(10.0)
        .items_center()
        .justify_between()
        .gap(10.0)
        .child(left_island)
        .child(right_island)
}

pub fn render_bottom_dock(
    state: &StageViewState,
    snapshot: &RenderSceneSnapshot,
    dock_width: f32,
) -> El {
    let mut stack = col().key("hud-bottom-dock").w(dock_width).gap(7.0);

    if snapshot.flow_active {
        if state.show_explain_card {
            if let Some(story) = render_flow_story_strip(snapshot, dock_width) {
                stack = stack.child(story);
            }
        }
        if let Some(scrubber) = render_flow_scrubber(state, snapshot, dock_width) {
            stack = stack.child(scrubber);
        }
    } else if let Some(inspector) = render_selected_entity_strip(snapshot, dock_width) {
        stack = stack.child(inspector);
    }

    stack
}

pub fn render_explore_launcher_pill(
    state: &StageViewState,
    snapshot: &RenderSceneSnapshot,
) -> El {
    let pal = palette();
    let mut island = frosted_island_row("hud-explore-launcher", &pal)
        .h(40.0)
        .px(8.0)
        .items_center()
        .gap(6.0);

    let flow_count = snapshot.available_flows.len();
    let mut has_action = false;

    if flow_count > 0 {
        has_action = true;
        let flow_label = match (snapshot.workspace_purpose, flow_count) {
            (WorkspacePurpose::Learn, 1) => "▶ Walkthrough".to_string(),
            (WorkspacePurpose::Learn, n) => format!("▶ Walkthroughs ({n}) ▾"),
            (_, 1) => "▶ Play Flow".to_string(),
            (_, n) => format!("▶ Flows ({n}) ▾"),
        };
        island = island.child(
            tactile_accent_button(
                "explore-flows-trigger",
                &pal,
                accent_color(AccentTone::Cyan),
                state.show_flows_popover,
            )
            .min_h(28.0)
            .px(10.0)
            .py(4.0)
            .on_press(move |s: &mut StageViewState| {
                if flow_count == 1 {
                    s.show_flows_popover = false;
                    s.director.handle_command(DirectorCommand::StartFlow(0));
                    s.sync_layout_insets();
                } else {
                    s.toggle_flows_popover();
                }
            })
            .child(
                text(flow_label)
                    .font(ui_tabular_font(11.0, 600.0))
                    .color(if state.show_flows_popover {
                        pal.text_primary
                    } else {
                        accent_badge_text_color(AccentTone::Cyan)
                    }),
            ),
        );
    }

    if snapshot.workspace_purpose == WorkspacePurpose::Learn
        || snapshot.workspace_notes.is_some()
    {
        has_action = true;
        island = island.child(
            tactile_accent_button(
                "explore-notes-trigger",
                &pal,
                accent_color(AccentTone::Violet),
                state.show_notes_drawer,
            )
            .min_h(28.0)
            .px(9.5)
            .py(4.0)
            .on_press(|s: &mut StageViewState| s.toggle_notes_drawer())
            .child(
                text("Deep Dive (e)")
                    .font(ui_font(10.8, 590.0))
                    .color(if state.show_notes_drawer {
                        pal.text_primary
                    } else {
                        accent_badge_text_color(AccentTone::Violet)
                    }),
            ),
        );
    }

    if snapshot.workspace_purpose == WorkspacePurpose::Build {
        has_action = true;
        let leaf_nodes: Vec<_> = snapshot
            .nodes
            .iter()
            .filter(|n| {
                !n.is_ghost
                    && n.child_count == 0
                    && !matches!(n.entity.kind, EntityKind::Actor | EntityKind::ExternalSystem)
            })
            .collect();
        let linked = leaf_nodes
            .iter()
            .filter(|n| n.entity.source.is_some())
            .count();
        let total = leaf_nodes.len();
        island = island.child(
            el().px(8.5)
                .py(4.0)
                .radius(RADIUS_CONTROL)
                .continuous_corners()
                .fill(with_alpha(accent_color(AccentTone::Emerald), 0.16))
                .border(1.0, with_alpha(accent_color(AccentTone::Emerald), 0.40))
                .child(
                    text(format!("Code Linked {linked}/{total}"))
                        .font(ui_tabular_font(10.6, 600.0))
                        .color(accent_badge_text_color(AccentTone::Emerald)),
                ),
        );
    }

    if !has_action {
        island = island.child(
            el().px(4.0).child(
                text("C4 Canvas · / Switch · m Mode")
                    .font(ui_font(10.6, 500.0))
                    .color(pal.text_secondary),
            ),
        );
    }

    island
}

fn render_selected_entity_strip(snapshot: &RenderSceneSnapshot, dock_width: f32) -> Option<El> {
    let pal = palette();
    let selected_path = snapshot.selected_node.as_ref()?;
    let node = snapshot
        .nodes
        .iter()
        .find(|n| !n.is_ghost && &n.entity.path == selected_path)?;
    let accent = entity_accent(node.entity.kind, node.runtime_accent);
    let badge_ink = entity_badge_ink(node.entity.kind, node.runtime_accent);
    let stacked = dock_width < 520.0;

    let mut title_row = row()
        .w_full()
        .items_center()
        .gap(7.0)
        .child(
            row()
                .items_center()
                .gap(4.5)
                .px(6.5)
                .py(2.5)
                .radius(RADIUS_BADGE)
                .continuous_corners()
                .fill(with_alpha(accent, 0.16))
                .border(1.0, with_alpha(accent, 0.36))
                .child(render_entity_kind_glyph(node.entity.kind, badge_ink))
                .child(
                    text(node.entity.kind.badge_label())
                        .font(ui_font(10.2, 600.0))
                        .color(badge_ink),
                ),
        )
        .child(
            text(node.entity.label.clone())
                .shrink()
                .min_w(0.0)
                .truncate()
                .font(ui_font(14.8, 640.0))
                .color(pal.text_primary),
        );
    if let Some(ref tech) = node.entity.tech {
        title_row = title_row.child(
            text(tech.clone())
                .max_w(160.0)
                .truncate()
                .font(code_mono_font(10.5, 500.0))
                .color(badge_ink),
        );
    }
    if node.child_count > 0 && !stacked {
        title_row = title_row.child(
            text(format!(
                "· {}",
                format_child_inventory(node.entity.level, node.child_count)
            ))
            .font(ui_tabular_font(10.5, 500.0))
            .color(pal.text_secondary),
        );
    }

    let mut info_col = col().justify_between().gap(5.5).child(title_row);
    if stacked {
        info_col = info_col.w_full();
    } else {
        info_col = info_col.grow(1.35).shrink().min_w(0.0);
    }

    if let Some(ref desc) = node.entity.description {
        let readable_body = blend_color(pal.text_primary, pal.text_secondary, 0.24, 1.0);
        info_col = info_col.child(
            text(desc.clone())
                .w_full()
                .max_lines(3)
                .font(ui_font(12.8, 460.0))
                .color(readable_body),
        );
    }

    let mut actions = row().items_center().gap(6.0);
    if node.child_count > 0 {
        let target = node.entity.path.clone();
        actions = actions.child(
            tactile_accent_button("inspector-dive-btn", &pal, accent, true)
                .min_h(27.0)
                .px(9.5)
                .py(3.5)
                .on_press(move |s: &mut StageViewState| {
                    s.code_preview = None;
                    s.director
                        .handle_command(DirectorCommand::DrillInto(target.clone()));
                })
                .child(
                    text("Zoom in ⤵ (Enter)")
                        .font(ui_font(11.0, 570.0))
                        .color(pal.text_primary),
                ),
        );
    }
    if node.entity.source.is_some() {
        let target = node.entity.path.clone();
        let code_btn_label = if node.child_count > 0 {
            "</> View Code (c)"
        } else {
            "</> View Code (Enter / c)"
        };
        actions = actions.child(
            tactile_accent_button(
                "inspector-code-btn",
                &pal,
                accent_color(AccentTone::Emerald),
                false,
            )
            .min_h(27.0)
            .px(9.5)
            .py(3.5)
            .on_press(move |s: &mut StageViewState| {
                s.open_code_for_entity(&target);
            })
            .child(
                text(code_btn_label)
                    .font(ui_font(11.0, 550.0))
                    .color(accent_badge_text_color(AccentTone::Emerald)),
            ),
        );
    }
    let touching_flows: Vec<usize> = snapshot
        .available_flows
        .iter()
        .filter(|f| {
            f.touched_entities.iter().any(|t| {
                t.is_same_or_descendant_of(&node.entity.path)
                    || node.entity.path.is_same_or_descendant_of(t)
            })
        })
        .map(|f| f.index)
        .collect();
    if touching_flows.len() == 1 {
        let only_idx = touching_flows[0];
        actions = actions.child(
            tactile_accent_button(
                "inspector-flow-run-btn",
                &pal,
                accent_color(AccentTone::Cyan),
                false,
            )
            .min_h(27.0)
            .px(9.0)
            .py(3.5)
            .on_press(move |s: &mut StageViewState| {
                s.show_flows_popover = false;
                s.director
                    .handle_command(DirectorCommand::StartFlow(only_idx));
                s.sync_layout_insets();
            })
            .child(
                text("▶ Run Flow")
                    .font(ui_font(10.8, 560.0))
                    .color(accent_badge_text_color(AccentTone::Cyan)),
            ),
        );
    } else if !snapshot.available_flows.is_empty() {
        let flow_cnt = if touching_flows.is_empty() {
            snapshot.available_flows.len()
        } else {
            touching_flows.len()
        };
        actions = actions.child(
            tactile_accent_button(
                "inspector-flows-btn",
                &pal,
                accent_color(AccentTone::Cyan),
                false,
            )
            .min_h(27.0)
            .px(9.0)
            .py(3.5)
            .on_press(|s: &mut StageViewState| s.toggle_flows_popover())
            .child(
                text(format!("▶ Flows ({flow_cnt})"))
                    .font(ui_tabular_font(10.8, 560.0))
                    .color(accent_badge_text_color(AccentTone::Cyan)),
            ),
        );
    }
    if node.entity.notes.is_some() || snapshot.workspace_purpose == WorkspacePurpose::Learn {
        actions = actions.child(
            tactile_accent_button(
                "inspector-notes-btn",
                &pal,
                accent_color(AccentTone::Violet),
                false,
            )
            .min_h(27.0)
            .px(9.0)
            .py(3.5)
            .on_press(|s: &mut StageViewState| s.toggle_notes_drawer())
            .child(
                text("Deep Dive (e)")
                    .font(ui_font(10.8, 560.0))
                    .color(accent_badge_text_color(AccentTone::Violet)),
            ),
        );
    }
    actions = actions.child(
        tactile_neutral_button("inspector-close-btn", &pal)
            .min_h(27.0)
            .px(8.0)
            .py(3.5)
            .on_press(|s: &mut StageViewState| {
                s.director.handle_command(DirectorCommand::SelectNode(None));
            })
            .child(
                text("✕")
                    .font(ui_font(11.0, 540.0))
                    .color(pal.text_secondary),
            ),
    );
    info_col = info_col.child(actions);

    let mut rel_col = col()
        .padding(8.5)
        .gap(3.5)
        .radius(RADIUS_SUBPANEL)
        .continuous_corners()
        .fill(pal.surface_inset)
        .border(1.0, pal.hairline_subtle)
        .child(
            text(format!(
                "Connections ({})",
                snapshot.selected_relationships.len()
            ))
            .font(ui_tabular_font(10.2, 600.0))
            .color(accent_badge_text_color(AccentTone::Amber)),
        );
    if stacked {
        rel_col = rel_col.w_full();
    } else {
        rel_col = rel_col.grow(1.0).shrink().min_w(0.0);
    }

    for rel in snapshot.selected_relationships.iter().take(3) {
        let arrow = if rel.is_outbound { "→" } else { "←" };
        let proto = rel
            .protocol
            .as_deref()
            .map(|p| format!(" [{p}]"))
            .unwrap_or_default();
        let line = format!("{arrow} {}: {}{proto}", rel.peer_label, rel.label);
        rel_col = rel_col.child(
            text(line)
                .w_full()
                .truncate()
                .font(ui_font(11.6, 480.0))
                .color(pal.text_secondary),
        );
    }
    for todo in node.entity.todos.iter().take(2) {
        rel_col = rel_col.child(
            text(format!("@todo: {todo}"))
                .w_full()
                .truncate()
                .font(ui_font(10.5, 530.0))
                .color(pal.todo_coral),
        );
    }

    let container = if stacked {
        col()
            .key("hud-entity-inspector")
            .w(dock_width)
            .min_h(SELECTED_INSPECTOR_HEIGHT)
            .px(12.0)
            .py(10.0)
            .gap(10.0)
    } else {
        row()
            .key("hud-entity-inspector")
            .w(dock_width)
            .min_h(SELECTED_INSPECTOR_HEIGHT)
            .px(12.0)
            .py(10.0)
            .gap(12.0)
            .justify_between()
    };

    Some(
        frosted_hud_panel(container, &pal, RADIUS_ISLAND)
            .border(1.0, with_alpha(accent, 0.42))
            .transition(
                Transition::offset(0.0, 10.0)
                    .combined(Transition::scale(0.97))
                    .combined(Transition::opacity()),
            )
            .transition_motion(
                Curve::tween(0.18, Easing::EASE_OUT),
                Curve::tween(0.12, Easing::EASE_OUT),
            )
            .child(info_col)
            .child(rel_col),
    )
}

fn render_flow_story_strip(snapshot: &RenderSceneSnapshot, dock_width: f32) -> Option<El> {
    let pal = palette();
    let narrative = snapshot.narrative.as_ref()?;
    let has_inspect = !narrative.inspect_groups.is_empty();
    let stacked = has_inspect && dock_width < 540.0;

    let mut story_header = row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(8.0)
        .child(
            text(format!(
                "{} · Step {}/{}",
                narrative.flow_title,
                narrative.step_index + 1,
                narrative.total_steps
            ))
            .shrink()
            .min_w(0.0)
            .truncate()
            .font(ui_tabular_font(11.4, 630.0))
            .color(accent_badge_text_color(AccentTone::Cyan)),
        );
    if narrative.notes.is_some() || snapshot.workspace_purpose == WorkspacePurpose::Learn {
        story_header = story_header.child(
            tactile_accent_button(
                "story-deep-dive-btn",
                &pal,
                accent_color(AccentTone::Violet),
                false,
            )
            .min_h(24.0)
            .px(8.0)
            .py(2.5)
            .on_press(|s: &mut StageViewState| s.toggle_notes_drawer())
            .child(
                text("Deep Dive (e)")
                    .font(ui_font(10.4, 590.0))
                    .color(accent_badge_text_color(AccentTone::Violet)),
            ),
        );
    }

    let mut story_col = col()
        .gap(5.5)
        .child(story_header)
        .child(
            text(narrative.step_title.clone())
                .w_full()
                .max_lines(2)
                .font(ui_font(15.4, 650.0))
                .color(pal.text_primary),
        );
    if stacked || !has_inspect {
        story_col = story_col.w_full();
    } else {
        story_col = story_col.grow(1.26).shrink().min_w(0.0);
    }

    if let Some(ref explain) = narrative.explain {
        let readable_body = blend_color(pal.text_primary, pal.text_secondary, 0.22, 1.0);
        story_col = story_col.child(
            text(explain.clone())
                .w_full()
                .max_lines(4)
                .font(ui_font(13.2, 470.0).lh(19.0))
                .color(readable_body),
        );
    }

    let container = if stacked {
        col()
            .key("hud-story-strip")
            .w(dock_width)
            .min_h(124.0)
            .px(15.0)
            .py(12.0)
            .gap(10.0)
    } else {
        row()
            .key("hud-story-strip")
            .w(dock_width)
            .min_h(if has_inspect { 148.0 } else { 112.0 })
            .px(16.0)
            .py(12.0)
            .gap(16.0)
            .justify_between()
    };

    let mut strip = frosted_hud_panel(container, &pal, RADIUS_ISLAND)
        .transition(
            Transition::offset(0.0, 10.0)
                .combined(Transition::scale(0.97))
                .combined(Transition::opacity()),
        )
        .transition_motion(
            Curve::tween(0.18, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .child(story_col);

    if let Some(group) = narrative.inspect_groups.first() {
        let mut tbl = col()
            .padding(10.5)
            .gap(4.5)
            .radius(RADIUS_SUBPANEL)
            .continuous_corners()
            .fill(pal.surface_inset)
            .border(1.0, pal.hairline_subtle)
            .child(
                text(group.title.clone())
                    .w_full()
                    .truncate()
                    .font(ui_font(11.5, 630.0))
                    .color(accent_badge_text_color(AccentTone::Amber)),
            );
        if stacked {
            tbl = tbl.w_full();
        } else {
            tbl = tbl.grow(1.0).shrink().min_w(0.0);
        }
        for (k, v) in group.entries.iter().take(4) {
            let val_color = if v.contains("->") {
                accent_badge_text_color(AccentTone::Emerald)
            } else {
                pal.text_primary
            };
            tbl = tbl.child(
                row()
                    .w_full()
                    .items_center()
                    .gap(7.0)
                    .child(
                        text(format!("{k}:"))
                            .max_w(156.0)
                            .truncate()
                            .font(code_mono_font(11.4, 500.0))
                            .color(pal.text_secondary),
                    )
                    .child(
                        text(v.clone())
                            .shrink()
                            .min_w(0.0)
                            .truncate()
                            .font(code_mono_font(11.6, 560.0))
                            .color(val_color),
                    ),
            );
        }
        strip = strip.child(tbl);
    }

    Some(strip)
}

fn render_flow_scrubber(
    state: &StageViewState,
    snapshot: &RenderSceneSnapshot,
    dock_width: f32,
) -> Option<El> {
    let pal = palette();
    let compact = dock_width < 780.0;
    let Some(narrative) = snapshot.narrative.as_ref() else {
        return Some(
            frosted_island_row("hud-scrubber", &pal)
                .w(dock_width)
                .h(FLOW_SCRUBBER_HEIGHT)
                .px(12.0)
                .items_center()
                .justify_between()
                .gap(8.0)
                .radius(RADIUS_CONTROL + 5.0)
                .child(
                    text("No flow steps defined")
                        .font(ui_font(11.0, 500.0))
                        .color(pal.text_secondary),
                )
                .child(
                    tactile_accent_button(
                        "scrubber-exit-flow",
                        &pal,
                        accent_color(AccentTone::Rose),
                        false,
                    )
                    .on_press(|s: &mut StageViewState| {
                        s.director.handle_command(DirectorCommand::ExitFlow);
                        s.sync_layout_insets();
                    })
                    .child(
                        text(if compact { "✕ Exit" } else { "✕ Exit (Esc)" })
                            .font(ui_font(10.6, 550.0))
                            .color(accent_badge_text_color(AccentTone::Rose)),
                    ),
                ),
        );
    };
    let remaining_secs = snapshot.step_remaining_s.ceil().max(1.0) as i32;
    let auto_label = if snapshot.flow_playing {
        if compact {
            format!("⏸ {remaining_secs:>2}s")
        } else {
            format!("⏸ Auto {remaining_secs:>2}s")
        }
    } else {
        "▶ Auto".to_string()
    };
    let speed_label = format!("{:.1}x", snapshot.playback_speed);

    let mut steps_inner = row().items_center().gap(4.0);
    for idx in 0..narrative.total_steps {
        let active = idx == narrative.step_index;
        let step_btn = if active {
            tactile_accent_button(
                format!("flow-step-{idx}"),
                &pal,
                accent_color(AccentTone::Blue),
                true,
            )
            .fill(accent_color(AccentTone::Blue))
            .border(1.0, accent_badge_text_color(AccentTone::Blue))
        } else {
            tactile_neutral_button(format!("flow-step-{idx}"), &pal)
        };
        steps_inner = steps_inner.child(
            step_btn
                .min_h(28.0)
                .min_w(27.0)
                .px(5.5)
                .py(0.0)
                .on_press(move |s: &mut StageViewState| {
                    s.director
                        .handle_command(DirectorCommand::JumpToStep(idx));
                })
                .child(
                    text(format!("{}", idx + 1))
                        .font(ui_tabular_font(11.0, if active { 640.0 } else { 520.0 }))
                        .color(if active {
                            pal.on_solid_accent
                        } else {
                            pal.text_primary
                        }),
                ),
        );
    }
    let steps_row = row()
        .key("scrubber-steps-scroll")
        .items_center()
        .shrink()
        .min_w(0.0)
        .scroll_x()
        .scroll_x_wheel(true)
        .scroll_edge_fade(12.0)
        .child(steps_inner);

    let left_transport = row()
        .items_center()
        .gap(6.0)
        .shrink()
        .min_w(0.0)
        .child(
            tactile_neutral_button("scrubber-prev", &pal)
                .on_press(|s: &mut StageViewState| {
                    s.director.handle_command(DirectorCommand::StepPrev);
                })
                .child(
                    text(if compact { "◀" } else { "◀ Prev" })
                        .font(ui_font(11.0, 530.0))
                        .color(pal.text_primary),
                ),
        )
        .child(
            tactile_accent_button(
                "scrubber-next",
                &pal,
                accent_color(AccentTone::Cyan),
                true,
            )
            .on_press(|s: &mut StageViewState| {
                s.director.handle_command(DirectorCommand::StepNext);
            })
            .child(
                text("Next ▶")
                    .font(ui_font(11.0, 590.0))
                    .color(pal.text_primary),
            ),
        )
        .child(steps_row)
        .child(
            tactile_neutral_button("scrubber-replay", &pal)
                .w(28.0)
                .px(0.0)
                .on_press(|s: &mut StageViewState| {
                    s.director.handle_command(DirectorCommand::ReplayStep);
                })
                .child(
                    text("↻")
                        .font(ui_font(12.0, 560.0))
                        .color(pal.text_primary),
                ),
        );

    let play_btn = if snapshot.flow_playing {
        tactile_accent_button(
            "scrubber-play",
            &pal,
            accent_color(AccentTone::Emerald),
            true,
        )
    } else {
        tactile_neutral_button("scrubber-play", &pal)
    };

    let mut right_actions = row()
        .items_center()
        .gap(5.5)
        .child(
            play_btn
                .w(if compact { 68.0 } else { 90.0 })
                .px(0.0)
                .on_press(|s: &mut StageViewState| {
                    s.director.handle_command(DirectorCommand::TogglePlay);
                })
                .child(
                    text(auto_label)
                        .font(ui_tabular_font(10.6, 560.0))
                        .color(pal.text_primary),
                ),
        )
        .child(
            tactile_neutral_button("scrubber-speed", &pal)
                .w(40.0)
                .px(0.0)
                .on_press(|s: &mut StageViewState| {
                    s.director.handle_command(DirectorCommand::CycleSpeed);
                })
                .child(
                    text(speed_label)
                        .font(ui_tabular_font(10.6, 510.0))
                        .color(pal.text_secondary),
                ),
        );

    if snapshot.available_flows.len() > 1 {
        let count = snapshot.available_flows.len();
        right_actions = right_actions.child(
            tactile_accent_button(
                "scrubber-flow-switch",
                &pal,
                accent_color(AccentTone::Violet),
                state.show_flows_popover,
            )
            .on_press(|s: &mut StageViewState| {
                s.toggle_flows_popover();
            })
            .child(
                text(if compact {
                    format!("Flows ({count})")
                } else {
                    format!("Flows ({count}) ▾")
                })
                .font(ui_tabular_font(10.6, 540.0))
                .color(if state.show_flows_popover {
                    pal.text_primary
                } else {
                    accent_badge_text_color(AccentTone::Violet)
                }),
            ),
        );
    }

    let story_btn = if state.show_explain_card {
        tactile_accent_button(
            "btn-toggle-explain",
            &pal,
            accent_color(AccentTone::Cyan),
            false,
        )
    } else {
        tactile_neutral_button("btn-toggle-explain", &pal)
    };

    right_actions = right_actions
        .child(
            story_btn
                .on_press(|s: &mut StageViewState| {
                    s.show_explain_card = !s.show_explain_card;
                    s.sync_layout_insets();
                })
                .child(
                    text(if compact { "Story" } else { "Story (i)" })
                        .font(ui_font(10.6, 530.0))
                        .color(pal.text_primary),
                ),
        )
        .child(
            tactile_accent_button(
                "scrubber-exit-flow",
                &pal,
                accent_color(AccentTone::Rose),
                false,
            )
            .on_press(|s: &mut StageViewState| {
                s.director.handle_command(DirectorCommand::ExitFlow);
                s.sync_layout_insets();
            })
            .child(
                text(if compact { "✕ Exit" } else { "✕ Exit (Esc)" })
                    .font(ui_font(10.6, 550.0))
                    .color(accent_badge_text_color(AccentTone::Rose)),
            ),
        );

    Some(
        frosted_island_row("hud-scrubber", &pal)
            .w(dock_width)
            .h(FLOW_SCRUBBER_HEIGHT)
            .px(10.0)
            .items_center()
            .justify_between()
            .gap(8.0)
            .radius(RADIUS_CONTROL + 5.0)
            .child(left_transport)
            .child(right_actions),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_inventory_uses_explicit_domain_nouns() {
        assert_eq!(format_child_inventory(EntityLevel::Root, 1), "1 container");
        assert_eq!(format_child_inventory(EntityLevel::Root, 5), "5 containers");
        assert_eq!(
            format_child_inventory(EntityLevel::Container, 1),
            "1 component"
        );
        assert_eq!(
            format_child_inventory(EntityLevel::Container, 3),
            "3 components"
        );
        assert_eq!(format_child_inventory(EntityLevel::Component, 2), "2 items");
    }

    #[test]
    fn flow_pill_labels_avoid_hotkey_style_parenthesized_counts() {
        assert_eq!(
            format_flow_pill_label("1. Order Flow", 32, 4),
            "▶ 1. Order Flow · 4 steps"
        );
        assert_eq!(
            format_flow_pill_label("Single Step", 32, 1),
            "▶ Single Step"
        );
        assert_eq!(
            format_flow_pill_label("OAuth 2.0 Authorization (5 Frames)", 42, 5),
            "▶ OAuth 2.0 Authorization (5 Frames)"
        );
    }
}
