use std::path::PathBuf;

use c4_model::AccentTone;
use c4_portal_choreography::{DirectorCommand, FlowSummary};
use rune::{Curve, Easing, El, Transition, col, el, row, text};

use crate::StageViewState;
use crate::components::{frosted_glass_surface, tactile_accent_button, tactile_neutral_button};
use crate::hud::format_flow_pill_label;
use crate::theme::{
    ALL_STAGE_THEMES, RADIUS_BADGE, RADIUS_CONTROL, RADIUS_ISLAND, RADIUS_SUBPANEL, StageThemeId,
    accent_badge_text_color, accent_color, code_mono_font, palette, ui_font, ui_tabular_font,
    with_alpha,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StageDeckKind {
    CurrentSession,
    Collection(String),
    Recent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageLoadRequest {
    pub path: PathBuf,
    pub deck: StageDeckKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageCatalogEntry {
    pub path: PathBuf,
    pub title: String,
    pub file_name: String,
    pub flow_count: usize,
    pub is_active: bool,
    pub badge: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageCatalogSection {
    pub deck: StageDeckKind,
    pub title: String,
    pub short_label: String,
    pub accent: AccentTone,
    pub is_builtin_library: bool,
    pub entries: Vec<StageCatalogEntry>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StageCatalogModel {
    pub active_deck_badge: Option<String>,
    pub active_deck_accent: Option<AccentTone>,
    pub sections: Vec<StageCatalogSection>,
}

impl StageCatalogModel {
    pub fn flat_requests(&self) -> Vec<StageLoadRequest> {
        let mut out = Vec::new();
        for section in &self.sections {
            for entry in &section.entries {
                out.push(StageLoadRequest {
                    path: entry.path.clone(),
                    deck: section.deck.clone(),
                });
            }
        }
        out
    }

    pub fn filtered_sections(&self, tab: usize, filter: &str) -> Vec<&StageCatalogSection> {
        let needle = filter.trim().to_ascii_lowercase();
        if !needle.is_empty() {
            return self
                .sections
                .iter()
                .filter(|sec| {
                    let sec_match = sec.title.to_ascii_lowercase().contains(&needle);
                    sec.entries.iter().any(|e| {
                        sec_match
                            || e.title.to_ascii_lowercase().contains(&needle)
                            || e.file_name.to_ascii_lowercase().contains(&needle)
                    })
                })
                .collect();
        }
        let want_library = tab == 1;
        self.sections
            .iter()
            .filter(|sec| sec.is_builtin_library == want_library)
            .collect()
    }

    pub fn filtered_requests(&self, tab: usize, filter: &str) -> Vec<StageLoadRequest> {
        let needle = filter.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        for section in self.filtered_sections(tab, filter) {
            let sec_match = !needle.is_empty() && section.title.to_ascii_lowercase().contains(&needle);
            for entry in &section.entries {
                if needle.is_empty()
                    || sec_match
                    || entry.title.to_ascii_lowercase().contains(&needle)
                    || entry.file_name.to_ascii_lowercase().contains(&needle)
                {
                    out.push(StageLoadRequest {
                        path: entry.path.clone(),
                        deck: section.deck.clone(),
                    });
                }
            }
        }
        out
    }

    pub fn active_filtered_index(&self, tab: usize, filter: &str) -> Option<usize> {
        let needle = filter.trim().to_ascii_lowercase();
        let mut idx = 0usize;
        for section in self.filtered_sections(tab, filter) {
            let sec_match = !needle.is_empty() && section.title.to_ascii_lowercase().contains(&needle);
            for entry in &section.entries {
                if needle.is_empty()
                    || sec_match
                    || entry.title.to_ascii_lowercase().contains(&needle)
                    || entry.file_name.to_ascii_lowercase().contains(&needle)
                {
                    if entry.is_active {
                        return Some(idx);
                    }
                    idx += 1;
                }
            }
        }
        None
    }

    pub fn count_entries_in_tab(&self, tab: usize) -> usize {
        let want_library = tab == 1;
        self.sections
            .iter()
            .filter(|sec| sec.is_builtin_library == want_library)
            .map(|sec| sec.entries.len())
            .sum()
    }

    pub fn active_is_in_library_only(&self) -> bool {
        let in_project = self
            .sections
            .iter()
            .filter(|s| !s.is_builtin_library)
            .any(|s| s.entries.iter().any(|e| e.is_active));
        let in_library = self
            .sections
            .iter()
            .filter(|s| s.is_builtin_library)
            .any(|s| s.entries.iter().any(|e| e.is_active));
        in_library && !in_project
    }

    pub fn active_flat_index(&self) -> Option<usize> {
        let mut idx = 0usize;
        for section in &self.sections {
            for entry in &section.entries {
                if entry.is_active {
                    return Some(idx);
                }
                idx += 1;
            }
        }
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFlowPills {
    pub visible: Vec<(usize, String)>,
    pub hidden_count: usize,
}

pub fn plan_visible_flow_pills(
    flows: &[FlowSummary],
    available_width: f32,
    mut measure_text: impl FnMut(&str) -> f32,
) -> PlannedFlowPills {
    if flows.is_empty() {
        return PlannedFlowPills {
            visible: Vec::new(),
            hidden_count: 0,
        };
    }

    let safe_avail = available_width.max(120.0);
    let slot_count = flows.len().min(3) as f32;
    let per_slot = safe_avail / slot_count;
    let max_chars = if per_slot >= 300.0 {
        44
    } else if per_slot >= 235.0 {
        32
    } else if per_slot >= 185.0 {
        24
    } else {
        18
    };

    let pill_gap = 6.0;
    let pill_padding = 22.0;
    let candidates: Vec<(usize, String, f32)> = flows
        .iter()
        .map(|flow| {
            let label = format_flow_pill_label(&flow.title, max_chars, flow.step_count);
            let width = measure_text(&label) + pill_padding;
            (flow.index, label, width)
        })
        .collect();

    let total_all_width: f32 = candidates
        .iter()
        .enumerate()
        .map(|(i, (_, _, w))| if i > 0 { w + pill_gap } else { *w })
        .sum();
    if total_all_width <= safe_avail {
        return PlannedFlowPills {
            visible: candidates
                .into_iter()
                .map(|(idx, label, _)| (idx, label))
                .collect(),
            hidden_count: 0,
        };
    }

    let more_pill_reserve = 92.0;
    let budget = (safe_avail - more_pill_reserve - pill_gap).max(110.0);
    let mut visible = Vec::new();
    let mut used = 0.0;

    for (pos, (idx, label, width)) in candidates.into_iter().enumerate() {
        let addition = if pos == 0 { width } else { width + pill_gap };
        if pos == 0 || used + addition <= budget {
            used += addition;
            visible.push((idx, label));
        } else {
            break;
        }
    }

    let hidden_count = flows.len().saturating_sub(visible.len());
    PlannedFlowPills {
        visible,
        hidden_count,
    }
}

pub fn render_flows_popover(
    flows: &[FlowSummary],
    active_flow_id: Option<&str>,
    highlighted_idx: usize,
    modal_width: f32,
) -> El {
    let pal = palette();
    let header = row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(10.0)
        .child(
            row()
                .items_center()
                .gap(7.0)
                .child(
                    el().px(6.5)
                        .py(2.0)
                        .radius(RADIUS_BADGE)
                        .continuous_corners()
                        .fill(with_alpha(accent_color(AccentTone::Cyan), 0.18))
                        .border(1.0, with_alpha(accent_color(AccentTone::Cyan), 0.42))
                        .child(
                            text(format!("{} Animations", flows.len()))
                                .font(ui_tabular_font(10.4, 620.0))
                                .color(accent_badge_text_color(AccentTone::Cyan)),
                        ),
                )
                .child(
                    text("Select flow to animate")
                        .font(ui_font(11.6, 560.0))
                        .color(pal.text_primary),
                ),
        )
        .child(
            tactile_neutral_button("flows-popover-close", &pal)
                .min_h(24.0)
                .px(7.0)
                .py(2.5)
                .on_press(|s: &mut StageViewState| {
                    s.show_flows_popover = false;
                })
                .child(
                    text("✕ Esc")
                        .font(ui_font(10.4, 520.0))
                        .color(pal.text_secondary),
                ),
        );

    let mut list = col().w_full().gap(5.0);
    for (row_idx, flow) in flows.iter().enumerate() {
        let is_active = active_flow_id == Some(flow.id.as_str());
        let is_cursor = row_idx == highlighted_idx;
        let target_idx = flow.index;
        let step_noun = if flow.step_count == 1 { "step" } else { "steps" };

        let mut item = if is_active {
            tactile_accent_button(
                format!("popover-flow-row-{row_idx}"),
                &pal,
                accent_color(AccentTone::Emerald),
                true,
            )
        } else if is_cursor {
            tactile_accent_button(
                format!("popover-flow-row-{row_idx}"),
                &pal,
                accent_color(AccentTone::Cyan),
                false,
            )
        } else {
            tactile_neutral_button(format!("popover-flow-row-{row_idx}"), &pal)
        };

        let mut right_meta = row().items_center().gap(6.0).child(
            text(format!("{} {step_noun}", flow.step_count))
                .font(ui_tabular_font(10.4, 500.0))
                .color(pal.text_secondary),
        );
        if is_active {
            right_meta = right_meta.child(
                el().px(6.0)
                    .py(1.5)
                    .radius(RADIUS_BADGE)
                    .continuous_corners()
                    .fill(with_alpha(accent_color(AccentTone::Emerald), 0.22))
                    .border(1.0, with_alpha(accent_color(AccentTone::Emerald), 0.48))
                    .child(
                        text("● Active")
                            .font(ui_font(10.0, 620.0))
                            .color(accent_badge_text_color(AccentTone::Emerald)),
                    ),
            );
        }

        item = item
            .w_full()
            .min_h(34.0)
            .px(10.0)
            .py(6.0)
            .justify_between()
            .gap(10.0)
            .on_press(move |s: &mut StageViewState| {
                if s.director.is_flow_active() {
                    s.director
                        .handle_command(DirectorCommand::SwitchFlow(target_idx));
                } else {
                    s.director
                        .handle_command(DirectorCommand::StartFlow(target_idx));
                }
                s.show_flows_popover = false;
                s.sync_layout_insets();
            })
            .child(
                row()
                    .items_center()
                    .gap(8.0)
                    .shrink()
                    .min_w(0.0)
                    .child(
                        el().min_w(20.0)
                            .h(20.0)
                            .px(5.0)
                            .radius(RADIUS_BADGE)
                            .continuous_corners()
                            .items_center()
                            .justify_center()
                            .fill(pal.surface_inset)
                            .border(1.0, pal.hairline_subtle)
                            .child(
                                text(format!("{}", row_idx + 1))
                                    .font(ui_tabular_font(10.2, 600.0))
                                    .color(accent_badge_text_color(AccentTone::Cyan)),
                            ),
                    )
                    .child(
                        text(flow.title.clone())
                            .shrink()
                            .min_w(0.0)
                            .truncate()
                            .font(ui_font(11.6, 560.0))
                            .color(pal.text_primary),
                    ),
            )
            .child(right_meta);

        list = list.child(item);
    }

    let footer = text("↑/↓ Navigate · Enter or 1-9 Launch · Shift+F Toggle")
        .font(ui_font(10.2, 460.0))
        .color(pal.text_muted);

    frosted_glass_surface(
        col()
            .key("hud-flows-popover")
            .w(modal_width)
            .padding(12.0)
            .gap(9.0),
        &pal,
        RADIUS_ISLAND,
    )
    .on_background_press(|_: &mut StageViewState| {})
    .transition(
        Transition::offset(0.0, 8.0)
            .combined(Transition::scale(0.97))
            .combined(Transition::opacity()),
    )
    .transition_motion(
        Curve::tween(0.16, Easing::EASE_OUT),
        Curve::tween(0.11, Easing::EASE_OUT),
    )
    .child(header)
    .child(list)
    .child(footer)
}

pub fn render_catalog_drawer(
    catalog: &StageCatalogModel,
    active_tab: usize,
    filter: &str,
    cursor: usize,
    modal_width: f32,
    max_body_height: f32,
) -> El {
    let pal = palette();
    let project_count = catalog.count_entries_in_tab(0);
    let library_count = catalog.count_entries_in_tab(1);
    let needle = filter.trim().to_ascii_lowercase();
    let filtering_all = !needle.is_empty();

    let header = row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(12.0)
        .child(
            row()
                .items_center()
                .gap(7.0)
                .shrink()
                .min_w(0.0)
                .child(
                    el().px(6.5)
                        .py(2.0)
                        .radius(RADIUS_BADGE)
                        .continuous_corners()
                        .fill(with_alpha(accent_color(AccentTone::Blue), 0.18))
                        .border(1.0, with_alpha(accent_color(AccentTone::Blue), 0.42))
                        .child(
                            text("Visioner Switcher")
                                .font(ui_font(10.4, 620.0))
                                .color(accent_badge_text_color(AccentTone::Blue)),
                        ),
                )
                .child(
                    text("Open diagram")
                        .font(ui_font(12.8, 620.0))
                        .color(pal.text_primary),
                ),
        )
        .child(
            tactile_neutral_button("catalog-close-btn", &pal)
                .on_press(|s: &mut StageViewState| {
                    s.show_catalog_drawer = false;
                })
                .child(
                    text("✕ Esc")
                        .font(ui_font(10.8, 520.0))
                        .color(pal.text_secondary),
                ),
        );

    let tab_project = if active_tab == 0 && !filtering_all {
        tactile_accent_button(
            "catalog-tab-project",
            &pal,
            accent_color(AccentTone::Emerald),
            true,
        )
    } else {
        tactile_neutral_button("catalog-tab-project", &pal)
    }
    .grow(1.0)
    .min_h(30.0)
    .px(10.0)
    .py(4.0)
    .on_press(|s: &mut StageViewState| {
        s.catalog_tab = 0;
        s.catalog_filter.clear();
        s.catalog_cursor = 0;
    })
    .child(
        text(format!("Project & Client C4 ({project_count})"))
            .font(ui_tabular_font(11.0, if active_tab == 0 && !filtering_all { 630.0 } else { 520.0 }))
            .color(if active_tab == 0 && !filtering_all {
                pal.text_primary
            } else {
                pal.text_secondary
            }),
    );

    let tab_library = if active_tab == 1 && !filtering_all {
        tactile_accent_button(
            "catalog-tab-library",
            &pal,
            accent_color(AccentTone::Cyan),
            true,
        )
    } else {
        tactile_neutral_button("catalog-tab-library", &pal)
    }
    .grow(1.0)
    .min_h(30.0)
    .px(10.0)
    .py(4.0)
    .on_press(|s: &mut StageViewState| {
        s.catalog_tab = 1;
        s.catalog_filter.clear();
        s.catalog_cursor = 0;
    })
    .child(
        text(format!("Learning Library ({library_count})"))
            .font(ui_tabular_font(11.0, if active_tab == 1 && !filtering_all { 630.0 } else { 520.0 }))
            .color(if active_tab == 1 && !filtering_all {
                pal.text_primary
            } else {
                pal.text_secondary
            }),
    );

    let tabs_row = row().w_full().gap(6.0).child(tab_project).child(tab_library);

    let filter_bar = row()
        .key("catalog-filter-bar")
        .w_full()
        .items_center()
        .justify_between()
        .gap(8.0)
        .px(10.0)
        .py(7.0)
        .radius(RADIUS_CONTROL)
        .continuous_corners()
        .fill(pal.surface_inset)
        .border(
            1.0,
            if filtering_all {
                with_alpha(accent_color(AccentTone::Cyan), 0.55)
            } else {
                pal.hairline_subtle
            },
        )
        .child(
            text(if filtering_all {
                format!("Search: {filter}│")
            } else {
                "Type to filter diagrams across all decks…".to_string()
            })
            .shrink()
            .min_w(0.0)
            .truncate()
            .font(if filtering_all {
                code_mono_font(11.4, 560.0)
            } else {
                ui_font(11.0, 460.0)
            })
            .color(if filtering_all {
                pal.text_primary
            } else {
                pal.text_muted
            }),
        )
        .child(
            text(if filtering_all { "Searching all" } else { "Tab switches" })
                .font(ui_font(10.0, 500.0))
                .color(pal.text_muted),
        );

    let visible_sections = catalog.filtered_sections(active_tab, filter);
    let mut sections_col = col().w_full().padding(8.0).gap(12.0);
    let mut flat_idx = 0usize;

    for (sec_idx, section) in visible_sections.iter().enumerate() {
        let sec_accent = accent_color(section.accent);
        let sec_ink = accent_badge_text_color(section.accent);
        let sec_match = filtering_all && section.title.to_ascii_lowercase().contains(&needle);
        let matched_entries: Vec<&StageCatalogEntry> = section
            .entries
            .iter()
            .filter(|entry| {
                !filtering_all
                    || sec_match
                    || entry.title.to_ascii_lowercase().contains(&needle)
                    || entry.file_name.to_ascii_lowercase().contains(&needle)
            })
            .collect();
        let count_noun = if matched_entries.len() == 1 {
            "diagram"
        } else {
            "diagrams"
        };

        let mut sec_box = col().w_full().gap(5.0).child(
            row()
                .w_full()
                .items_center()
                .justify_between()
                .px(4.0)
                .child(
                    row()
                        .items_center()
                        .gap(6.5)
                        .child(el().size(7.0, 7.0).radius(4.0).fill(sec_accent))
                        .child(
                            text(section.title.clone())
                                .font(ui_font(11.4, 640.0))
                                .color(sec_ink),
                        ),
                )
                .child(
                    text(format!("{} {count_noun}", matched_entries.len()))
                        .font(ui_tabular_font(10.2, 500.0))
                        .color(pal.text_muted),
                ),
        );

        if matched_entries.is_empty() && section.deck == StageDeckKind::CurrentSession && !filtering_all {
            sec_box = sec_box.child(
                el().w_full()
                    .px(10.0)
                    .py(8.0)
                    .radius(RADIUS_CONTROL)
                    .continuous_corners()
                    .fill(with_alpha(pal.surface_elevated, 0.55))
                    .border(1.0, pal.hairline_subtle)
                    .child(
                        text("No project diagrams opened in this session yet — run /vis or press Tab for Learning Library.")
                            .w_full()
                            .font(ui_font(10.8, 450.0))
                            .color(pal.text_muted),
                    ),
            );
        }

        for entry in matched_entries {
            let is_cursor = flat_idx == cursor;
            let row_key = format!("catalog-row-{sec_idx}-{flat_idx}");
            let load_req = StageLoadRequest {
                path: entry.path.clone(),
                deck: section.deck.clone(),
            };
            let flow_noun = if entry.flow_count == 1 {
                "flow"
            } else {
                "flows"
            };

            let row_btn = if entry.is_active {
                tactile_accent_button(row_key, &pal, sec_accent, true)
            } else if is_cursor {
                tactile_accent_button(row_key, &pal, sec_accent, false)
            } else {
                tactile_neutral_button(row_key, &pal)
            };

            let mut sub_row = row().items_center().gap(6.0).child(
                text(entry.file_name.clone())
                    .truncate()
                    .font(code_mono_font(10.2, 460.0))
                    .color(pal.text_muted),
            );
            if let Some(ref tag) = entry.badge {
                sub_row = sub_row.child(
                    el().px(5.0)
                        .py(1.0)
                        .radius(4.0)
                        .continuous_corners()
                        .fill(with_alpha(sec_accent, 0.14))
                        .border(1.0, with_alpha(sec_accent, 0.32))
                        .child(
                            text(tag.clone())
                                .font(ui_font(9.6, 560.0))
                                .color(sec_ink),
                        ),
                );
            }

            let mut right_meta = row().items_center().gap(6.0);
            if entry.flow_count > 0 {
                right_meta = right_meta.child(
                    text(format!("{} {flow_noun}", entry.flow_count))
                        .font(ui_tabular_font(10.2, 500.0))
                        .color(pal.text_secondary),
                );
            }
            if entry.is_active {
                right_meta = right_meta.child(
                    el().px(6.0)
                        .py(1.5)
                        .radius(RADIUS_BADGE)
                        .continuous_corners()
                        .fill(with_alpha(accent_color(AccentTone::Emerald), 0.22))
                        .border(1.0, with_alpha(accent_color(AccentTone::Emerald), 0.48))
                        .child(
                            text("● Active")
                                .font(ui_font(10.0, 620.0))
                                .color(accent_badge_text_color(AccentTone::Emerald)),
                        ),
                );
            }

            sec_box = sec_box.child(
                row_btn
                    .w_full()
                    .min_h(44.0)
                    .px(10.0)
                    .py(6.5)
                    .justify_between()
                    .gap(10.0)
                    .on_press(move |s: &mut StageViewState| {
                        s.request_load_stage = Some(load_req.clone());
                        s.show_catalog_drawer = false;
                        s.catalog_filter.clear();
                    })
                    .child(
                        col()
                            .gap(2.0)
                            .shrink()
                            .min_w(0.0)
                            .child(
                                text(entry.title.clone())
                                    .w_full()
                                    .truncate()
                                    .font(ui_font(11.8, 590.0))
                                    .color(pal.text_primary),
                            )
                            .child(sub_row),
                    )
                    .child(right_meta),
            );
            flat_idx += 1;
        }

        sections_col = sections_col.child(sec_box);
    }

    if filtering_all && flat_idx == 0 {
        sections_col = sections_col.child(
            el().w_full()
                .px(12.0)
                .py(14.0)
                .radius(RADIUS_CONTROL)
                .continuous_corners()
                .fill(with_alpha(pal.surface_elevated, 0.55))
                .border(1.0, pal.hairline_subtle)
                .child(
                    text(format!("No diagrams matching \"{filter}\". Press Backspace to clear."))
                        .w_full()
                        .font(ui_font(11.2, 470.0))
                        .color(pal.text_muted),
                ),
        );
    }

    let scroll_box = el()
        .key("hud-catalog-scroll")
        .w_full()
        .max_h(max_body_height.max(160.0))
        .radius(RADIUS_SUBPANEL)
        .continuous_corners()
        .fill(pal.surface_inset)
        .border(1.0, pal.hairline_subtle)
        .scroll(rune::ScrollSpec::default())
        .child(sections_col);

    let footer = text("Type to search · ↑/↓ Navigate · Tab Switch Deck · Enter Open · / Toggle")
        .font(ui_font(10.2, 460.0))
        .color(pal.text_muted);

    frosted_glass_surface(
        col()
            .key("hud-catalog-drawer")
            .w(modal_width)
            .padding(14.0)
            .gap(9.0),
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
    .child(tabs_row)
    .child(filter_bar)
    .child(scroll_box)
    .child(footer)
}

pub fn render_theme_picker(active: StageThemeId, cursor: usize, modal_width: f32) -> El {
    let pal = palette();
    let header = row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(12.0)
        .child(
            col()
                .gap(3.0)
                .shrink()
                .min_w(0.0)
                .child(
                    row()
                        .items_center()
                        .gap(7.0)
                        .child(
                            el().px(6.5)
                                .py(2.0)
                                .radius(RADIUS_BADGE)
                                .continuous_corners()
                                .fill(with_alpha(accent_color(AccentTone::Violet), 0.18))
                                .border(1.0, with_alpha(accent_color(AccentTone::Violet), 0.42))
                                .child(
                                    text("Theme Palette")
                                        .font(ui_font(10.4, 620.0))
                                        .color(accent_badge_text_color(AccentTone::Violet)),
                                ),
                        )
                        .child(
                            text("10 Popular Themes")
                                .font(ui_font(12.6, 620.0))
                                .color(pal.text_primary),
                        ),
                )
                .child(
                    text("↑/↓/←/→ Live preview · Enter or Click apply · Shift+T quick cycle")
                        .w_full()
                        .truncate()
                        .font(ui_font(10.5, 450.0))
                        .color(pal.text_secondary),
                ),
        )
        .child(
            tactile_neutral_button("theme-picker-close", &pal)
                .on_press(|s: &mut StageViewState| {
                    s.cancel_theme_picker();
                })
                .child(
                    text("✕ Esc")
                        .font(ui_font(10.8, 520.0))
                        .color(pal.text_secondary),
                ),
        );

    let single_column = modal_width < 460.0;
    let mut grid = col().w_full().gap(7.0);
    let step = if single_column { 1 } else { 2 };

    let mut idx = 0usize;
    while idx < ALL_STAGE_THEMES.len() {
        let mut pair_row = row().w_full().gap(7.0);
        for offset in 0..step {
            let item_idx = idx + offset;
            if item_idx >= ALL_STAGE_THEMES.len() {
                break;
            }
            let theme = ALL_STAGE_THEMES[item_idx];
            let is_active = theme == active;
            let is_cursor = item_idx == cursor;
            let swatches = theme.swatch_colors();

            let mut swatch_row = row().items_center().gap(3.5);
            for (sw_i, sw_color) in swatches.iter().enumerate() {
                swatch_row = swatch_row.child(
                    el().key(format!("theme-sw-{item_idx}-{sw_i}"))
                        .size(10.0, 10.0)
                        .radius(5.0)
                        .fill(*sw_color)
                        .border(1.0, pal.hairline_hover),
                );
            }

            let mut title_line = row()
                .w_full()
                .items_center()
                .justify_between()
                .gap(6.0)
                .child(
                    row()
                        .items_center()
                        .gap(5.5)
                        .shrink()
                        .min_w(0.0)
                        .child(
                            text(theme.display_name())
                                .shrink()
                                .min_w(0.0)
                                .truncate()
                                .font(ui_font(11.6, if is_active { 640.0 } else { 560.0 }))
                                .color(pal.text_primary),
                        )
                        .child(
                            text(if theme.is_light() { "Light" } else { "Dark" })
                                .font(ui_font(9.6, 520.0))
                                .color(pal.text_muted),
                        ),
                );

            if is_active {
                title_line = title_line.child(
                    el().px(5.5)
                        .py(1.0)
                        .radius(RADIUS_BADGE)
                        .continuous_corners()
                        .fill(with_alpha(accent_color(AccentTone::Emerald), 0.22))
                        .border(1.0, with_alpha(accent_color(AccentTone::Emerald), 0.48))
                        .child(
                            text("● Active")
                                .font(ui_font(9.6, 620.0))
                                .color(accent_badge_text_color(AccentTone::Emerald)),
                        ),
                );
            } else {
                let hotkey_lbl = if item_idx == 9 {
                    "0".to_string()
                } else {
                    format!("{}", item_idx + 1)
                };
                title_line = title_line.child(
                    text(hotkey_lbl)
                        .font(ui_tabular_font(10.0, 500.0))
                        .color(pal.text_muted),
                );
            }

            let card_btn = if is_active {
                tactile_accent_button(
                    format!("theme-card-{item_idx}"),
                    &pal,
                    accent_color(AccentTone::Emerald),
                    true,
                )
            } else if is_cursor {
                tactile_accent_button(
                    format!("theme-card-{item_idx}"),
                    &pal,
                    accent_color(AccentTone::Violet),
                    false,
                )
            } else {
                tactile_neutral_button(format!("theme-card-{item_idx}"), &pal)
            };

            pair_row = pair_row.child(
                card_btn
                    .grow(1.0)
                    .min_w(0.0)
                    .min_h(52.0)
                    .px(10.0)
                    .py(7.0)
                    .on_press(move |s: &mut StageViewState| {
                        s.apply_theme(theme);
                        s.theme_before_preview = None;
                        s.show_theme_picker = false;
                    })
                    .child(
                        col()
                            .w_full()
                            .gap(5.0)
                            .child(title_line)
                            .child(swatch_row),
                    ),
            );
        }
        grid = grid.child(pair_row);
        idx += step;
    }

    let footer = text("1-9 / 0 Instant pick · t Toggle · Persisted across sessions")
        .font(ui_font(10.2, 460.0))
        .color(pal.text_muted);

    frosted_glass_surface(
        col()
            .key("hud-theme-picker")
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
        Curve::tween(0.16, Easing::EASE_OUT),
        Curve::tween(0.11, Easing::EASE_OUT),
    )
    .child(header)
    .child(grid)
    .child(footer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_flows() -> Vec<FlowSummary> {
        vec![
            FlowSummary {
                index: 0,
                id: "auth_code".to_string(),
                title: "1. Auth Code + PKCE (C1 -> C4 Walkthrough)".to_string(),
                step_count: 6,
                touched_entities: Vec::new(),
            },
            FlowSummary {
                index: 1,
                id: "attack".to_string(),
                title: "2. Attack Defense: Stolen Auth Code Blocked".to_string(),
                step_count: 3,
                touched_entities: Vec::new(),
            },
            FlowSummary {
                index: 2,
                id: "refresh".to_string(),
                title: "3. Refresh Rotation & Replay Family Revocation".to_string(),
                step_count: 3,
                touched_entities: Vec::new(),
            },
        ]
    }

    #[test]
    fn wide_bar_shows_all_three_flows_with_zero_overflow() {
        let flows = sample_flows();
        let planned = plan_visible_flow_pills(&flows, 1080.0, |s| s.chars().count() as f32 * 6.4);
        assert_eq!(planned.visible.len(), 3);
        assert_eq!(planned.hidden_count, 0);
    }

    #[test]
    fn narrow_bar_never_clips_partial_pills_and_counts_hidden_flows() {
        let flows = sample_flows();
        let planned = plan_visible_flow_pills(&flows, 560.0, |s| s.chars().count() as f32 * 6.4);
        assert!(planned.visible.len() >= 1);
        assert!(planned.visible.len() < 3);
        assert_eq!(planned.visible.len() + planned.hidden_count, 3);
    }
}
