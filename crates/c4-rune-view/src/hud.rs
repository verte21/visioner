use c4_model::AccentTone;
use c4_portal_choreography::{DirectorCommand, RenderSceneSnapshot};
use rune::{El, col, el, row, text};

use crate::StageViewState;
use crate::theme::{PALETTE, accent_color, entity_accent, ui_font, with_alpha};

pub fn render_top_bar(state: &StageViewState, snapshot: &RenderSceneSnapshot) -> El {
    let mut crumbs_row = row().gap(6.0);
    for (idx, crumb) in snapshot.breadcrumbs.iter().enumerate() {
        if idx > 0 {
            crumbs_row = crumbs_row.child(
                text("›")
                    .font(ui_font(12.0, 500.0))
                    .color(PALETTE.text_muted),
            );
        }
        let target_scope = crumb.scope.clone();
        let is_last = idx + 1 == snapshot.breadcrumbs.len();
        crumbs_row = crumbs_row.child(
            el().key(format!("crumb-{idx}"))
                .px(8.0)
                .py(4.0)
                .radius(6.0)
                .fill(if is_last {
                    with_alpha(accent_color(AccentTone::Blue), 0.25)
                } else {
                    with_alpha(PALETTE.border_subtle, 0.25)
                })
                .on_press(move |s: &mut StageViewState| {
                    s.director
                        .handle_command(DirectorCommand::AscendTo(target_scope.clone()));
                    s.code_preview = None;
                })
                .child(
                    text(crumb.label.clone())
                        .font(ui_font(12.0, if is_last { 560.0 } else { 460.0 }))
                        .color(if is_last {
                            PALETTE.text_primary
                        } else {
                            PALETTE.text_secondary
                        }),
                ),
        );
    }

    let zoom_pct = (snapshot.camera_zoom * 100.0).round() as i32;
    let controls = row()
        .gap(6.0)
        .child(
            el().key("btn-hist-prev")
                .px(7.0)
                .py(4.0)
                .radius(6.0)
                .fill(with_alpha(PALETTE.border_subtle, 0.28))
                .on_press(|s: &mut StageViewState| s.request_prev_history = true)
                .child(
                    text("◀ [")
                        .font(ui_font(11.0, 460.0))
                        .color(PALETTE.text_secondary),
                ),
        )
        .child(
            el().key("btn-hist-next")
                .px(7.0)
                .py(4.0)
                .radius(6.0)
                .fill(with_alpha(PALETTE.border_subtle, 0.28))
                .on_press(|s: &mut StageViewState| s.request_next_history = true)
                .child(
                    text("] ▶")
                        .font(ui_font(11.0, 460.0))
                        .color(PALETTE.text_secondary),
                ),
        )
        .child(
            el().key("btn-zoom-out")
                .px(7.0)
                .py(4.0)
                .radius(6.0)
                .fill(with_alpha(PALETTE.border_subtle, 0.28))
                .on_press(|s: &mut StageViewState| {
                    let center = c4_layout::Point::new(s.viewport.0 * 0.5, s.viewport.1 * 0.5);
                    s.director.handle_command(DirectorCommand::ZoomAround {
                        factor: 0.82,
                        cursor_screen: center,
                    });
                })
                .child(
                    text("−")
                        .font(ui_font(12.0, 560.0))
                        .color(PALETTE.text_primary),
                ),
        )
        .child(
            el().key("btn-zoom-fit")
                .px(8.0)
                .py(4.0)
                .radius(6.0)
                .fill(with_alpha(PALETTE.border_subtle, 0.28))
                .on_press(|s: &mut StageViewState| {
                    s.director.handle_command(DirectorCommand::FitViewport);
                })
                .child(
                    text(format!("{zoom_pct}%"))
                        .font(ui_font(11.0, 500.0))
                        .color(PALETTE.text_secondary),
                ),
        )
        .child(
            el().key("btn-zoom-in")
                .px(7.0)
                .py(4.0)
                .radius(6.0)
                .fill(with_alpha(PALETTE.border_subtle, 0.28))
                .on_press(|s: &mut StageViewState| {
                    let center = c4_layout::Point::new(s.viewport.0 * 0.5, s.viewport.1 * 0.5);
                    s.director.handle_command(DirectorCommand::ZoomAround {
                        factor: 1.22,
                        cursor_screen: center,
                    });
                })
                .child(
                    text("+")
                        .font(ui_font(12.0, 560.0))
                        .color(PALETTE.text_primary),
                ),
        )
        .child(
            el().key("btn-toggle-explain")
                .px(8.0)
                .py(4.0)
                .radius(6.0)
                .fill(if state.show_explain_card {
                    with_alpha(accent_color(AccentTone::Cyan), 0.28)
                } else {
                    with_alpha(PALETTE.border_subtle, 0.28)
                })
                .on_press(|s: &mut StageViewState| {
                    s.show_explain_card = !s.show_explain_card;
                })
                .child(
                    text("Explain (i)")
                        .font(ui_font(11.0, 500.0))
                        .color(PALETTE.text_primary),
                ),
        )
        .child(
            el().key("btn-native-popout")
                .px(8.0)
                .py(4.0)
                .radius(6.0)
                .fill(with_alpha(accent_color(AccentTone::Violet), 0.28))
                .on_press(|s: &mut StageViewState| s.request_native_toggle = true)
                .child(
                    text("120Hz (w)")
                        .font(ui_font(11.0, 500.0))
                        .color(PALETTE.text_primary),
                ),
        );

    row()
        .key("hud-topbar")
        .w_full()
        .px(14.0)
        .py(8.0)
        .gap(12.0)
        .fill(with_alpha(PALETTE.surface_elevated, 0.94))
        .border(1.0, PALETTE.border_subtle)
        .child(
            text(snapshot.workspace_title.clone())
                .font(ui_font(13.0, 600.0))
                .color(PALETTE.text_primary),
        )
        .child(crumbs_row)
        .child(controls)
}

pub fn render_explain_and_inspector_card(
    state: &StageViewState,
    snapshot: &RenderSceneSnapshot,
) -> Option<El> {
    if !state.show_explain_card {
        return None;
    }

    let mut card = col()
        .key("hud-explain-card")
        .w(344.0)
        .padding(14.0)
        .gap(10.0)
        .radius(12.0)
        .fill(with_alpha(PALETTE.surface_elevated, 0.96))
        .border(1.0, PALETTE.border_subtle);

    let mut has_content = false;

    if let Some(ref narrative) = snapshot.narrative {
        has_content = true;
        card = card
            .child(
                text(format!(
                    "{} · {}/{}",
                    narrative.flow_title,
                    narrative.step_index + 1,
                    narrative.total_steps
                ))
                .font(ui_font(10.5, 560.0))
                .color(accent_color(AccentTone::Cyan)),
            )
            .child(
                text(narrative.step_title.clone())
                    .w_full()
                    .wrap()
                    .font(ui_font(13.5, 600.0))
                    .color(PALETTE.text_primary),
            );
        if let Some(ref explain) = narrative.explain {
            card = card.child(
                text(explain.clone())
                    .w_full()
                    .wrap()
                    .font(ui_font(12.0, 440.0))
                    .color(PALETTE.text_secondary),
            );
        }

        for group in &narrative.inspect_groups {
            let mut tbl = col()
                .w_full()
                .padding(8.0)
                .gap(4.0)
                .radius(8.0)
                .fill(with_alpha(PALETTE.canvas_bg, 0.85))
                .border(1.0, with_alpha(PALETTE.border_subtle, 0.65))
                .child(
                    text(group.title.clone())
                        .font(ui_font(10.5, 560.0))
                        .color(accent_color(AccentTone::Amber)),
                );
            for (k, v) in &group.entries {
                let val_color = if v.contains("->") {
                    accent_color(AccentTone::Emerald)
                } else {
                    PALETTE.text_primary
                };
                tbl = tbl.child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .child(
                            text(format!("{k}:"))
                                .font(ui_font(11.0, 460.0))
                                .color(PALETTE.text_muted),
                        )
                        .child(
                            text(v.clone())
                                .font(ui_font(11.0, 500.0))
                                .color(val_color),
                        ),
                );
            }
            card = card.child(tbl);
        }
    }

    if let Some(ref selected_path) = snapshot.selected_node {
        if let Some(node) = snapshot.nodes.iter().find(|n| &n.entity.path == selected_path) {
            has_content = true;
            let accent = entity_accent(node.entity.kind, node.runtime_accent);
            let mut inspector = col()
                .w_full()
                .padding(10.0)
                .gap(6.0)
                .radius(8.0)
                .fill(with_alpha(PALETTE.canvas_bg, 0.72))
                .border(1.0, with_alpha(accent, 0.65))
                .child(
                    text(format!(
                        "{} [{}]",
                        node.entity.label,
                        node.entity.kind.badge_label()
                    ))
                    .font(ui_font(12.5, 580.0))
                    .color(PALETTE.text_primary),
                );
            if let Some(ref tech) = node.entity.tech {
                inspector = inspector.child(
                    text(tech.clone())
                        .font(ui_font(11.0, 500.0))
                        .color(accent),
                );
            }
            if let Some(ref desc) = node.entity.description {
                inspector = inspector.child(
                    text(desc.clone())
                        .font(ui_font(11.5, 440.0))
                        .color(PALETTE.text_secondary),
                );
            }
            for todo in &node.entity.todos {
                inspector = inspector.child(
                    text(format!("@todo: {todo}"))
                        .font(ui_font(11.0, 500.0))
                        .color(PALETTE.todo_coral),
                );
            }

            let mut actions = row().gap(6.0);
            if node.child_count > 0 {
                let target = node.entity.path.clone();
                actions = actions.child(
                    el().key("inspector-dive-btn")
                        .px(8.0)
                        .py(4.0)
                        .radius(6.0)
                        .fill(with_alpha(accent, 0.28))
                        .on_press(move |s: &mut StageViewState| {
                            s.director
                                .handle_command(DirectorCommand::DrillInto(target.clone()));
                        })
                        .child(
                            text(format!("Dive ⤵ ({})", node.child_count))
                                .font(ui_font(11.0, 520.0))
                                .color(PALETTE.text_primary),
                        ),
                );
            }
            if node.entity.source.is_some() {
                let target = node.entity.path.clone();
                actions = actions.child(
                    el().key("inspector-code-btn")
                        .px(8.0)
                        .py(4.0)
                        .radius(6.0)
                        .fill(with_alpha(accent_color(AccentTone::Emerald), 0.25))
                        .on_press(move |s: &mut StageViewState| {
                            s.open_code_for_entity(&target);
                        })
                        .child(
                            text("Code (Enter)")
                                .font(ui_font(11.0, 520.0))
                                .color(PALETTE.text_primary),
                        ),
                );
            }
            inspector = inspector.child(actions);
            card = card.child(inspector);
        }
    }

    if has_content { Some(card) } else { None }
}

pub fn render_flow_scrubber(snapshot: &RenderSceneSnapshot) -> Option<El> {
    let narrative = snapshot.narrative.as_ref()?;
    let play_label = if snapshot.flow_playing {
        "⏸ Pause"
    } else {
        "▶ Play"
    };
    let speed_label = format!("{:.2}x", snapshot.playback_speed);

    let mut steps_row = row().gap(5.0);
    for idx in 0..narrative.total_steps {
        let active = idx == narrative.step_index;
        steps_row = steps_row.child(
            el().key(format!("flow-step-{idx}"))
                .px(8.0)
                .py(4.0)
                .radius(6.0)
                .fill(if active {
                    accent_color(AccentTone::Blue)
                } else {
                    with_alpha(PALETTE.border_subtle, 0.35)
                })
                .on_press(move |s: &mut StageViewState| {
                    s.director
                        .handle_command(DirectorCommand::JumpToStep(idx));
                })
                .child(
                    text(format!("{}", idx + 1))
                        .font(ui_font(11.0, 540.0))
                        .color(PALETTE.text_primary),
                ),
        );
    }

    Some(
        row()
            .key("hud-scrubber")
            .px(14.0)
            .py(8.0)
            .gap(10.0)
            .radius(12.0)
            .fill(with_alpha(PALETTE.surface_elevated, 0.96))
            .border(1.0, PALETTE.border_subtle)
            .child(
                el().key("scrubber-prev")
                    .px(8.0)
                    .py(4.0)
                    .radius(6.0)
                    .fill(with_alpha(PALETTE.border_subtle, 0.35))
                    .on_press(|s: &mut StageViewState| {
                        s.director.handle_command(DirectorCommand::StepPrev);
                    })
                    .child(
                        text("◀")
                            .font(ui_font(11.5, 520.0))
                            .color(PALETTE.text_primary),
                    ),
            )
            .child(
                el().key("scrubber-play")
                    .px(10.0)
                    .py(4.0)
                    .radius(6.0)
                    .fill(with_alpha(accent_color(AccentTone::Cyan), 0.32))
                    .on_press(|s: &mut StageViewState| {
                        s.director.handle_command(DirectorCommand::TogglePlay);
                    })
                    .child(
                        text(play_label)
                            .font(ui_font(11.5, 540.0))
                            .color(PALETTE.text_primary),
                    ),
            )
            .child(
                el().key("scrubber-next")
                    .px(8.0)
                    .py(4.0)
                    .radius(6.0)
                    .fill(with_alpha(PALETTE.border_subtle, 0.35))
                    .on_press(|s: &mut StageViewState| {
                        s.director.handle_command(DirectorCommand::StepNext);
                    })
                    .child(
                        text("▶")
                            .font(ui_font(11.5, 520.0))
                            .color(PALETTE.text_primary),
                    ),
            )
            .child(steps_row)
            .child(
                el().key("scrubber-speed")
                    .px(8.0)
                    .py(4.0)
                    .radius(6.0)
                    .fill(with_alpha(PALETTE.border_subtle, 0.30))
                    .on_press(|s: &mut StageViewState| {
                        s.director.handle_command(DirectorCommand::CycleSpeed);
                    })
                    .child(
                        text(speed_label)
                            .font(ui_font(11.0, 480.0))
                            .color(PALETTE.text_secondary),
                    ),
            )
            .child(
                el().key("scrubber-flow-switch")
                    .px(8.0)
                    .py(4.0)
                    .radius(6.0)
                    .fill(with_alpha(accent_color(AccentTone::Violet), 0.25))
                    .on_press(|s: &mut StageViewState| {
                        s.director.handle_command(DirectorCommand::CycleFlow);
                    })
                    .child(
                        text("Flow (f)")
                            .font(ui_font(11.0, 500.0))
                            .color(PALETTE.text_primary),
                    ),
            ),
    )
}
