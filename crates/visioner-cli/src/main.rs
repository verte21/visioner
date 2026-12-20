mod installer;
mod ipc;
mod native_window;
mod repo_scanner;
mod rex_bridge;
mod terminal_ui;

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use c4_dsl::{
    AppendFlowStepRequest, CheckReport, UpsertEntityRequest, add_todo_in_source,
    append_flow_step_in_source, import_mermaid_to_c4stage, link_entities_in_source,
    load_workspace_from_path, upsert_entity_in_source,
};
use c4_model::{
    C4Entity, C4WorkspaceModel, EntityKind, EntityLifecycleStatus, EntityPath, FlowOperation,
    WorkspacePurpose, build_worst_case_workspace,
};
use c4_portal_choreography::DirectorCommand;
use c4_rune_view::theme::{ALL_STAGE_THEMES, StageThemeId, set_active_theme};
use c4_rune_view::{
    RecordChoreographyMode, StageViewState, render_live_portal_snapshot_to_rgba,
    render_recorded_showcase_frames, render_snapshot_to_rgba,
};
use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};

use crate::installer::{install_visioner, uninstall_visioner};
use crate::ipc::{
    HistoryManifest, IpcCommand, ViewerEndpointKind, load_preferred_theme, read_viewer_status,
    save_preferred_theme, send_ipc_command, send_ipc_command_for_session,
};
use crate::native_window::run_native_gpu_window;
use crate::repo_scanner::{
    ScanOptions, emit_vision_from_scan, format_scan_report_markdown, scan_repository,
};
use crate::rex_bridge::open_rex_split;
use crate::terminal_ui::{TerminalUiOptions, run_terminal_kitty_ui};

#[derive(Parser)]
#[command(name = "visioner", version, about = "Interactive GPU C4 Architecture, Deep Learning & Code-Spec Engine")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    Open {
        file: PathBuf,
        #[arg(long)]
        split: Option<String>,
        #[arg(long, default_value_t = 0.56)]
        size: f32,
        #[arg(long)]
        native: bool,
        #[arg(long)]
        no_spawn: bool,
        #[arg(long)]
        play: bool,
        #[arg(long)]
        theme: Option<String>,
        #[arg(long)]
        purpose: Option<String>,
    },
    Watch {
        #[arg(long)]
        split: Option<String>,
        #[arg(long, default_value_t = 0.56)]
        size: f32,
        #[arg(long)]
        native: bool,
    },
    Ui {
        #[arg(long, default_value = "tty")]
        mode: String,
        #[arg(long)]
        session: Option<String>,
        #[arg(long)]
        source_block: Option<String>,
        #[arg(long)]
        path: Option<PathBuf>,
        #[arg(long)]
        follow_latest: bool,
        #[arg(long)]
        native: bool,
        #[arg(long)]
        play: bool,
        #[arg(long)]
        theme: Option<String>,
        #[arg(long)]
        purpose: Option<String>,
    },
    Purpose {
        mode: String,
    },
    Spec {
        file: PathBuf,
        entity: Option<String>,
        #[arg(long)]
        json: bool,
    },
    Scan {
        #[arg(default_value = ".")]
        path: PathBuf,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        emit_vision: Option<PathBuf>,
        #[arg(long, num_args = 0..=1, default_missing_value = "")]
        diff: Option<String>,
        #[arg(long, default_value_t = 6)]
        max_components: usize,
    },
    Drill {
        entity: String,
    },
    Ascend {
        scope: Option<String>,
    },
    Flow {
        action: String,
        value: Option<String>,
    },
    Focus {
        targets: Vec<String>,
    },
    Model {
        #[command(subcommand)]
        action: ModelCommands,
    },
    Query {
        file: PathBuf,
        #[arg(long)]
        scope: Option<String>,
        #[arg(long, default_value_t = 2)]
        depth: usize,
        #[arg(long)]
        json: bool,
    },
    Check {
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    ImportMermaid {
        input: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long, default_value = "Imported Mermaid")]
        title: String,
    },
    Verify {
        file: Option<PathBuf>,
        #[arg(long)]
        stress: bool,
        #[arg(long)]
        snap: PathBuf,
        #[arg(long, default_value_t = 1280)]
        width: u32,
        #[arg(long, default_value_t = 800)]
        height: u32,
        #[arg(long, default_value_t = 1.0)]
        zoom: f32,
        #[arg(long)]
        scope: Option<String>,
        #[arg(long)]
        selected: Option<String>,
        #[arg(long)]
        code: Option<String>,
        #[arg(long)]
        flow: Option<usize>,
        #[arg(long)]
        step: Option<usize>,
        #[arg(long)]
        mid_dive: bool,
        #[arg(long)]
        mid_ascend: bool,
        #[arg(long)]
        elapsed: Option<f64>,
        #[arg(long)]
        open_catalog: bool,
        #[arg(long)]
        open_notes: bool,
        #[arg(long)]
        open_flows: bool,
        #[arg(long)]
        open_themes: bool,
        #[arg(long)]
        theme: Option<String>,
        #[arg(long)]
        purpose: Option<String>,
    },
    Record {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value = "flow")]
        mode: String,
        #[arg(long, default_value_t = 1120)]
        width: u32,
        #[arg(long, default_value_t = 700)]
        height: u32,
        #[arg(long, default_value_t = 16)]
        fps: u32,
        #[arg(long, default_value_t = 4)]
        max_steps: usize,
        #[arg(long)]
        purpose: Option<String>,
        #[arg(long)]
        theme: Option<String>,
    },
    Theme {
        name: Option<String>,
    },
    Status {
        #[arg(long)]
        json: bool,
    },
    Schema,
    Install,
    Uninstall,
}

#[derive(Subcommand)]
enum ModelCommands {
    Upsert {
        file: PathBuf,
        path: String,
        #[arg(long)]
        kind: String,
        #[arg(long)]
        label: String,
        #[arg(long)]
        tech: Option<String>,
        #[arg(long)]
        source: Option<String>,
    },
    Link {
        file: PathBuf,
        from: String,
        arrow: String,
        to: String,
        label: String,
        #[arg(long)]
        protocol: Option<String>,
    },
    Todo {
        file: PathBuf,
        path: String,
        note: String,
    },
    FlowStep {
        file: PathBuf,
        flow_id: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        explain: Option<String>,
        #[arg(long)]
        source: Option<String>,
        #[arg(long)]
        drill_into: Option<String>,
        #[arg(long)]
        ascend_to: Option<String>,
        #[arg(long)]
        send: Option<String>,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Open {
            file,
            split,
            size,
            native,
            no_spawn,
            play,
            theme,
            purpose,
        } => {
            let parsed_theme = match theme {
                Some(ref raw) => Some(
                    StageThemeId::parse(raw)
                        .ok_or_else(|| anyhow::anyhow!("unknown theme '{raw}'"))?,
                ),
                None => None,
            };
            let parsed_purpose = match purpose {
                Some(ref raw) => Some(
                    WorkspacePurpose::parse(raw)
                        .ok_or_else(|| anyhow::anyhow!("unknown purpose '{raw}' (use c4, learn, or build)"))?,
                ),
                None => None,
            };
            if let Some(t) = parsed_theme {
                save_preferred_theme(t);
            }
            let abs = fs::canonicalize(&file).unwrap_or(file);
            let mut history = HistoryManifest::load_for_session(None);
            history.record_latest(&abs)?;

            let load_cmd = IpcCommand::LoadStage {
                path: abs.display().to_string(),
            };
            if native {
                let _ = send_ipc_command_for_session(
                    None,
                    &load_cmd,
                    Some(ViewerEndpointKind::Terminal),
                );
                if let Some(t) = parsed_theme {
                    let _ = send_ipc_command_for_session(
                        None,
                        &IpcCommand::SetTheme {
                            theme: t.slug().to_string(),
                        },
                        Some(ViewerEndpointKind::Terminal),
                    );
                }
                if let Some(p) = parsed_purpose {
                    let _ = send_ipc_command_for_session(
                        None,
                        &IpcCommand::SetPurpose {
                            purpose: p.slug().to_string(),
                        },
                        Some(ViewerEndpointKind::Terminal),
                    );
                }
                if send_ipc_command_for_session(
                    None,
                    &load_cmd,
                    Some(ViewerEndpointKind::Native),
                ) {
                    if let Some(t) = parsed_theme {
                        let _ = send_ipc_command_for_session(
                            None,
                            &IpcCommand::SetTheme {
                                theme: t.slug().to_string(),
                            },
                            Some(ViewerEndpointKind::Native),
                        );
                    }
                    if let Some(p) = parsed_purpose {
                        let _ = send_ipc_command_for_session(
                            None,
                            &IpcCommand::SetPurpose {
                                purpose: p.slug().to_string(),
                            },
                            Some(ViewerEndpointKind::Native),
                        );
                    }
                    if play {
                        let _ = send_ipc_command_for_session(
                            None,
                            &IpcCommand::FlowPlay,
                            Some(ViewerEndpointKind::Native),
                        );
                    }
                    return Ok(());
                }
                if no_spawn {
                    return Ok(());
                }
                return run_native_gpu_window(None, Some(abs), parsed_theme, parsed_purpose, play);
            }

            if send_ipc_command(&load_cmd) {
                if let Some(t) = parsed_theme {
                    let _ = send_ipc_command(&IpcCommand::SetTheme {
                        theme: t.slug().to_string(),
                    });
                }
                if let Some(p) = parsed_purpose {
                    let _ = send_ipc_command(&IpcCommand::SetPurpose {
                        purpose: p.slug().to_string(),
                    });
                }
                if play {
                    let _ = send_ipc_command(&IpcCommand::FlowPlay);
                }
                return Ok(());
            }
            if no_spawn {
                return Ok(());
            }
            if let Some(dir) = split {
                return open_rex_split(
                    &dir,
                    size,
                    Some(&abs),
                    true,
                    play,
                    parsed_purpose.map(|p| p.slug()),
                );
            }
            run_terminal_kitty_ui(TerminalUiOptions {
                mode: "tty".to_string(),
                session_id: None,
                source_block: None,
                initial_path: Some(abs),
                initial_theme: parsed_theme,
                initial_purpose: parsed_purpose,
                follow_latest: true,
                autoplay: play,
            })
        }
        Commands::Watch {
            split,
            size,
            native,
        } => {
            if native {
                return run_native_gpu_window(None, None, None, None, false);
            }
            if let Some(dir) = split {
                return open_rex_split(&dir, size, None, true, false, None);
            }
            run_terminal_kitty_ui(TerminalUiOptions {
                mode: "tty".to_string(),
                session_id: None,
                source_block: None,
                initial_path: None,
                initial_theme: None,
                initial_purpose: None,
                follow_latest: true,
                autoplay: false,
            })
        }
        Commands::Ui {
            mode,
            session,
            source_block,
            path,
            follow_latest,
            native,
            play,
            theme,
            purpose,
        } => {
            let parsed_theme = match theme {
                Some(ref raw) => Some(
                    StageThemeId::parse(raw)
                        .ok_or_else(|| anyhow::anyhow!("unknown theme '{raw}'"))?,
                ),
                None => None,
            };
            let parsed_purpose = match purpose {
                Some(ref raw) => Some(
                    WorkspacePurpose::parse(raw)
                        .ok_or_else(|| anyhow::anyhow!("unknown purpose '{raw}' (use c4, learn, or build)"))?,
                ),
                None => None,
            };
            if native {
                return run_native_gpu_window(session, path, parsed_theme, parsed_purpose, play);
            }
            run_terminal_kitty_ui(TerminalUiOptions {
                mode,
                session_id: session,
                source_block,
                initial_path: path,
                initial_theme: parsed_theme,
                initial_purpose: parsed_purpose,
                follow_latest,
                autoplay: play,
            })
        }
        Commands::Purpose { mode } => {
            let parsed = WorkspacePurpose::parse(&mode)
                .ok_or_else(|| anyhow::anyhow!("unknown purpose '{mode}' (use c4, learn, or build)"))?;
            let cmd = IpcCommand::SetPurpose {
                purpose: parsed.slug().to_string(),
            };
            if !send_ipc_command(&cmd) {
                bail!("no active visioner viewer listening");
            }
            println!("Purpose switched to {} ({})", parsed.display_title(), parsed.slug());
            Ok(())
        }
        Commands::Spec { file, entity, json } => {
            let doc = load_workspace_from_path(&file).map_err(anyhow::Error::msg)?;
            let target_path = match entity {
                Some(ref raw) => Some(EntityPath::parse(raw)?),
                None => None,
            };
            let report = build_architecture_spec_report(&doc.workspace, target_path.as_ref())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print!("{}", format_architecture_spec_markdown(&report));
            }
            Ok(())
        }
        Commands::Scan {
            path,
            json,
            emit_vision,
            diff,
            max_components,
        } => {
            let diff_revision = diff.map(|rev| {
                let trimmed = rev.trim().to_string();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                }
            });
            let report = scan_repository(&ScanOptions {
                root: path,
                max_components_per_container: max_components,
                diff_revision,
            })?;
            if let Some(ref out_path) = emit_vision {
                let dsl = emit_vision_from_scan(&report);
                let parsed = c4_dsl::parse_c4stage(&dsl, 0);
                if !parsed.diagnostics.is_empty() {
                    bail!(
                        "generated .vision failed validation: {:?}",
                        parsed.diagnostics
                    );
                }
                if let Some(parent) = out_path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    fs::create_dir_all(parent)?;
                }
                fs::write(out_path, dsl)?;
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print!("{}", format_scan_report_markdown(&report));
                if let Some(ref out_path) = emit_vision {
                    println!("\nEmitted Visioner diagram: {}", out_path.display());
                }
            }
            Ok(())
        }
        Commands::Drill { entity } => {
            if !send_ipc_command(&IpcCommand::Drill { path: entity }) {
                bail!("no active visioner viewer listening");
            }
            Ok(())
        }
        Commands::Ascend { scope } => {
            if !send_ipc_command(&IpcCommand::Ascend { scope }) {
                bail!("no active visioner viewer listening");
            }
            Ok(())
        }
        Commands::Flow { action, value } => {
            let cmd = match action.as_str() {
                "play" => IpcCommand::FlowPlay,
                "pause" => IpcCommand::FlowPause,
                "next" => IpcCommand::FlowNext,
                "prev" => IpcCommand::FlowPrev,
                "step" => {
                    let Some(raw_step) = value.as_deref() else {
                        bail!("usage: visioner flow step <1-based-step>");
                    };
                    let Ok(parsed_step) = raw_step.parse::<usize>() else {
                        bail!("invalid step number '{raw_step}' (expected positive integer)");
                    };
                    if parsed_step == 0 {
                        bail!("step index is 1-based (expected >= 1)");
                    }
                    IpcCommand::FlowStep {
                        index: parsed_step - 1,
                    }
                }
                "switch" => {
                    let Some(flow_id) = value.filter(|s| !s.trim().is_empty()) else {
                        bail!("usage: visioner flow switch <flow_id>");
                    };
                    IpcCommand::FlowSwitch { flow_id }
                }
                other => bail!("unknown flow action '{other}'"),
            };
            if !send_ipc_command(&cmd) {
                bail!("no active visioner viewer listening");
            }
            Ok(())
        }
        Commands::Focus { targets } => {
            if !send_ipc_command(&IpcCommand::Focus { targets }) {
                bail!("no active visioner viewer listening");
            }
            Ok(())
        }
        Commands::Model { action } => handle_model_command(action),
        Commands::Query {
            file,
            scope,
            depth,
            json,
        } => {
            let doc = load_workspace_from_path(&file).map_err(anyhow::Error::msg)?;
            let parsed_scope = match scope {
                Some(ref s) if s != "root" => Some(EntityPath::parse(s)?),
                _ => None,
            };
            let result = doc.workspace.query_scope(parsed_scope.as_ref(), depth);
            if json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "Workspace: {} ({} entities, {} projected edges)",
                    result.workspace_title,
                    result.entities.len(),
                    result.projected.relationships.len()
                );
            }
            Ok(())
        }
        Commands::Check { file, json } => {
            let doc = load_workspace_from_path(&file).map_err(anyhow::Error::msg)?;
            let report = CheckReport::from_diagnostics(doc.diagnostics);
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else if report.ok {
                println!("OK: {}", file.display());
            } else {
                for d in &report.diagnostics {
                    println!("{}:{}: [{}] {}", d.line, d.column, d.code, d.message);
                }
            }
            if !report.ok {
                std::process::exit(1);
            }
            Ok(())
        }
        Commands::ImportMermaid {
            input,
            output,
            title,
        } => {
            let raw = fs::read_to_string(&input)?;
            let converted = import_mermaid_to_c4stage(&raw, &title);
            if let Some(out_path) = output {
                fs::write(&out_path, converted)?;
                println!("Wrote {}", out_path.display());
            } else {
                print!("{converted}");
            }
            Ok(())
        }
        Commands::Verify {
            file,
            stress,
            snap,
            width,
            height,
            zoom,
            scope,
            selected,
            code,
            flow,
            step,
            mid_dive,
            mid_ascend,
            elapsed,
            open_catalog,
            open_notes,
            open_flows,
            open_themes,
            theme,
            purpose,
        } => {
            let active_theme = match theme {
                Some(ref raw) => StageThemeId::parse(raw)
                    .ok_or_else(|| anyhow::anyhow!("unknown theme '{raw}'"))?,
                None => load_preferred_theme(),
            };
            let parsed_purpose = match purpose {
                Some(ref raw) => Some(
                    WorkspacePurpose::parse(raw)
                        .ok_or_else(|| anyhow::anyhow!("unknown purpose '{raw}'"))?,
                ),
                None => None,
            };
            set_active_theme(active_theme);
            let (mut workspace, root) = if stress {
                (build_worst_case_workspace(), PathBuf::from("."))
            } else if let Some(ref f) = file {
                let doc = load_workspace_from_path(f).map_err(anyhow::Error::msg)?;
                let r = f
                    .parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| PathBuf::from("."));
                (doc.workspace, r)
            } else {
                bail!("pass a .vision or .c4stage file path or --stress");
            };
            if let Some(p) = parsed_purpose {
                workspace.purpose = p;
            }
            if let Some(ref sc) = scope {
                if sc != "root" && (mid_dive || mid_ascend) {
                    let ep = EntityPath::parse(sc)?;
                    let rgba = render_live_portal_snapshot_to_rgba(
                        workspace,
                        root,
                        ep,
                        mid_ascend,
                        elapsed.unwrap_or(0.25),
                        width,
                        height,
                        1.0,
                    )
                    .map_err(anyhow::Error::msg)?;
                    write_png(&snap, width, height, &rgba)?;
                    println!("Saved snapshot: {}", snap.display());
                    return Ok(());
                }
            }
            let mut state = StageViewState::new(workspace, root, (width as f32, height as f32));
            state.theme = active_theme;
            let mut verify_history = HistoryManifest::load_for_session(None);
            state.history_position = verify_history.position_for_path(file.as_deref());
            state.catalog = verify_history.build_catalog_model(file.as_deref());
            if stress {
                state.stress_mode_active = true;
            }
            if let Some(ref sc) = scope {
                if sc != "root" {
                    let ep = EntityPath::parse(sc)?;
                    state.director.handle_command(DirectorCommand::DrillInto(ep));
                    for _ in 0..60 {
                        state.director.advance_clock(1.0 / 60.0);
                    }
                }
            }
            if let Some(ref sel) = selected {
                let ep = EntityPath::parse(sel)?;
                state.handle_node_click(ep);
                for _ in 0..20 {
                    state.director.advance_clock(1.0 / 60.0);
                }
            }
            if let Some(ref code_target) = code {
                let ep = EntityPath::parse(code_target)?;
                state.open_code_for_entity(&ep);
            }
            if let Some(flow_idx) = flow {
                state
                    .director
                    .handle_command(DirectorCommand::SwitchFlow(flow_idx));
                state.sync_layout_insets();
            }
            if let Some(step_idx) = step {
                state
                    .director
                    .handle_command(DirectorCommand::JumpToStep(step_idx.saturating_sub(1)));
                state.sync_layout_insets();
                let ticks = (elapsed.unwrap_or(1.2) * 60.0).round() as usize;
                for _ in 0..ticks {
                    state.director.advance_clock(1.0 / 60.0);
                }
            } else if let Some(el_s) = elapsed {
                let ticks = (el_s * 60.0).round() as usize;
                for _ in 0..ticks {
                    state.director.advance_clock(1.0 / 60.0);
                }
            }
            if (zoom - 1.0).abs() > 0.01 {
                state.director.handle_command(DirectorCommand::ZoomAround {
                    factor: zoom,
                    cursor_screen: c4_layout::Point::new(width as f32 * 0.5, height as f32 * 0.5),
                });
                for _ in 0..45 {
                    state.director.advance_clock(1.0 / 60.0);
                }
            }
            if open_flows {
                state.toggle_flows_popover();
            }
            if open_catalog {
                state.toggle_catalog_drawer();
            }
            if open_notes {
                state.toggle_notes_drawer();
            }
            if open_themes {
                state.toggle_theme_picker();
            }
            let rgba = render_snapshot_to_rgba(state, width, height, 1.0)
                .map_err(anyhow::Error::msg)?;
            write_png(&snap, width, height, &rgba)?;
            println!("Saved snapshot: {}", snap.display());
            Ok(())
        }
        Commands::Record {
            file,
            output,
            mode,
            width,
            height,
            fps,
            max_steps,
            purpose,
            theme,
        } => {
            let active_theme = match theme {
                Some(ref raw) => StageThemeId::parse(raw)
                    .ok_or_else(|| anyhow::anyhow!("unknown theme '{raw}'"))?,
                None => load_preferred_theme(),
            };
            let parsed_purpose = match purpose {
                Some(ref raw) => Some(
                    WorkspacePurpose::parse(raw)
                        .ok_or_else(|| anyhow::anyhow!("unknown purpose '{raw}'"))?,
                ),
                None => None,
            };
            let record_mode = match mode.trim().to_ascii_lowercase().as_str() {
                "flow" | "walkthrough" => RecordChoreographyMode::FlowWalkthrough,
                "portal" | "tour" | "c4" => RecordChoreographyMode::PortalTour,
                other => bail!("unknown record mode '{other}' (use flow or portal)"),
            };
            let doc = load_workspace_from_path(&file).map_err(anyhow::Error::msg)?;
            let mut workspace = doc.workspace;
            if let Some(p) = parsed_purpose {
                workspace.purpose = p;
            }
            let root = file
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| PathBuf::from("."));
            set_active_theme(active_theme);
            let mut state = StageViewState::new(workspace, root, (width as f32, height as f32));
            state.theme = active_theme;
            let mut rec_history = HistoryManifest::load_for_session(None);
            state.history_position = rec_history.position_for_path(Some(&file));
            state.catalog = rec_history.build_catalog_model(Some(&file));

            let frames = render_recorded_showcase_frames(
                state,
                record_mode,
                width,
                height,
                fps,
                max_steps,
            )
            .map_err(anyhow::Error::msg)?;
            let frame_count = frames.len();
            let tmp_dir = std::env::temp_dir().join(format!("visioner_rec_{}", std::process::id()));
            let _ = fs::remove_dir_all(&tmp_dir);
            fs::create_dir_all(&tmp_dir)?;

            let mut frame_paths = Vec::with_capacity(frame_count);
            for (idx, rgba) in frames.iter().enumerate() {
                let frame_path = tmp_dir.join(format!("frame_{idx:04}.png"));
                write_png(&frame_path, width, height, rgba)?;
                frame_paths.push(frame_path);
            }

            if let Some(parent) = output.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent)?;
            }

            let img2webp_bin = resolve_img2webp_binary().ok_or_else(|| {
                anyhow::anyhow!(
                    "img2webp not found in PATH or /opt/homebrew/bin (install `webp`)"
                )
            })?;
            let frame_ms = (1000 / fps.clamp(8, 30)).max(20);
            let mut cmd = std::process::Command::new(img2webp_bin);
            cmd.args([
                "-loop",
                "0",
                "-d",
                &frame_ms.to_string(),
                "-lossy",
                "-q",
                "82",
                "-m",
                "4",
            ]);
            for fp in &frame_paths {
                cmd.arg(fp);
            }
            cmd.arg("-o").arg(&output);
            let status = cmd.status()?;
            let _ = fs::remove_dir_all(&tmp_dir);
            if !status.success() {
                bail!("img2webp exited with status {status}");
            }
            let bytes = fs::metadata(&output).map(|m| m.len()).unwrap_or(0);
            println!(
                "Recorded {} ({frame_count} frames @ {fps} fps, {:.1} KB)",
                output.display(),
                bytes as f64 / 1024.0
            );
            Ok(())
        }
        Commands::Theme { name } => {
            if let Some(raw) = name {
                let parsed = StageThemeId::parse(&raw)
                    .ok_or_else(|| anyhow::anyhow!("unknown theme '{raw}'"))?;
                save_preferred_theme(parsed);
                let cmd = IpcCommand::SetTheme {
                    theme: parsed.slug().to_string(),
                };
                let _ = send_ipc_command_for_session(None, &cmd, Some(ViewerEndpointKind::Terminal));
                let _ = send_ipc_command_for_session(None, &cmd, Some(ViewerEndpointKind::Native));
                println!("Theme set to {} ({})", parsed.display_name(), parsed.slug());
            } else {
                let current = load_preferred_theme();
                for t in ALL_STAGE_THEMES {
                    let marker = if t == current { "*" } else { " " };
                    let mode = if t.is_light() { "light" } else { "dark" };
                    println!("{marker} {:<18} {:<20} ({mode})", t.slug(), t.display_name());
                }
            }
            Ok(())
        }
        Commands::Status { json } => {
            let Some(status) = read_viewer_status(None) else {
                bail!("no active or recent visioner viewer state found");
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&status)?);
            } else {
                println!(
                    "Visioner: {} [{}] ({})",
                    status.workspace_title,
                    status.workspace_purpose,
                    status.stage_path.as_deref().unwrap_or("embedded")
                );
                println!(
                    "Scope: {} | Selected: {}",
                    status.active_scope,
                    status.selected_node.as_deref().unwrap_or("none")
                );
                if status.flow_active {
                    println!(
                        "Flow: {} ({}/{}: {})",
                        status.flow_title.as_deref().unwrap_or("-"),
                        status.step_index.unwrap_or(0),
                        status.total_steps.unwrap_or(0),
                        status.step_title.as_deref().unwrap_or("-")
                    );
                } else {
                    println!("Mode: IcePanel C4 Explore");
                }
            }
            Ok(())
        }
        Commands::Schema => {
            print_c4stage_schema();
            Ok(())
        }
        Commands::Install => install_visioner(),
        Commands::Uninstall => uninstall_visioner(),
    }
}

fn handle_model_command(action: ModelCommands) -> Result<()> {
    match action {
        ModelCommands::Upsert {
            file,
            path,
            kind,
            label,
            tech,
            source,
        } => {
            let raw = fs::read_to_string(&file)?;
            let ep = EntityPath::parse(&path)?;
            let updated = upsert_entity_in_source(
                &raw,
                &UpsertEntityRequest {
                    path: &ep,
                    kind: &kind,
                    label: &label,
                    tech: tech.as_deref(),
                    source: source.as_deref(),
                },
            );
            fs::write(&file, updated)?;
        }
        ModelCommands::Link {
            file,
            from,
            arrow,
            to,
            label,
            protocol,
        } => {
            if !matches!(arrow.trim(), "->" | "-->") {
                bail!("invalid relationship arrow '{arrow}' (expected '->')");
            }
            let raw = fs::read_to_string(&file)?;
            let from_ep = EntityPath::parse(&from)?;
            let to_ep = EntityPath::parse(&to)?;
            let updated =
                link_entities_in_source(&raw, &from_ep, &to_ep, &label, protocol.as_deref());
            fs::write(&file, updated)?;
        }
        ModelCommands::Todo { file, path, note } => {
            let raw = fs::read_to_string(&file)?;
            let ep = EntityPath::parse(&path)?;
            let updated = add_todo_in_source(&raw, &ep, &note);
            fs::write(&file, updated)?;
        }
        ModelCommands::FlowStep {
            file,
            flow_id,
            title,
            explain,
            source,
            drill_into,
            ascend_to,
            send,
        } => {
            let raw = fs::read_to_string(&file)?;
            let updated = append_flow_step_in_source(
                &raw,
                &AppendFlowStepRequest {
                    flow_id: &flow_id,
                    step_title: &title,
                    explain: explain.as_deref(),
                    source: source.as_deref(),
                    drill_into: drill_into.as_deref(),
                    ascend_to: ascend_to.as_deref(),
                    send: send.as_deref(),
                },
            );
            fs::write(&file, updated)?;
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpecContractLink {
    pub peer_path: String,
    pub peer_label: String,
    pub label: String,
    pub protocol: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpecFlowBehavior {
    pub flow_id: String,
    pub flow_title: String,
    pub step_title: String,
    pub explain: Option<String>,
    pub actions: Vec<String>,
    pub inspect_invariants: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityCodeSpec {
    pub path: String,
    pub label: String,
    pub kind: String,
    pub level: String,
    pub status: String,
    pub tech: Option<String>,
    pub source: Option<String>,
    pub description: Option<String>,
    pub notes: Option<String>,
    pub todos: Vec<String>,
    pub inbound_contracts: Vec<SpecContractLink>,
    pub outbound_contracts: Vec<SpecContractLink>,
    pub flow_behaviors: Vec<SpecFlowBehavior>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchitectureSpecReport {
    pub workspace_title: String,
    pub purpose: String,
    pub workspace_notes: Option<String>,
    pub target_scope: Option<String>,
    pub entities: Vec<EntityCodeSpec>,
}

pub fn build_architecture_spec_report(
    workspace: &C4WorkspaceModel,
    target: Option<&EntityPath>,
) -> Result<ArchitectureSpecReport> {
    let mut selected: Vec<&C4Entity> = if let Some(target_path) = target {
        let Some(root_entity) = workspace.entity(target_path) else {
            bail!("entity '{}' not found in workspace", target_path.as_str());
        };
        let mut list = vec![root_entity];
        for child in workspace.children_of(Some(target_path)) {
            list.push(child);
        }
        list
    } else {
        let mut list: Vec<&C4Entity> = workspace
            .entities()
            .filter(|e| {
                !workspace.has_children(&e.path)
                    && !matches!(e.kind, EntityKind::Actor | EntityKind::ExternalSystem)
            })
            .collect();
        list.sort_by_key(|e| {
            let proposed_rank = if e.status == EntityLifecycleStatus::Proposed {
                0
            } else {
                1
            };
            let unlinked_rank = if e.source.is_none() { 0 } else { 1 };
            (proposed_rank, unlinked_rank)
        });
        list
    };

    if selected.is_empty() {
        selected = workspace.entities().collect();
    }

    let mut specs = Vec::with_capacity(selected.len());
    for entity in selected {
        let mut inbound = Vec::new();
        let mut outbound = Vec::new();
        for rel in workspace.relationships() {
            let from_matches = rel.from.is_same_or_descendant_of(&entity.path);
            let to_matches = rel.to.is_same_or_descendant_of(&entity.path);
            if from_matches && !to_matches {
                let peer_label = workspace
                    .entity(&rel.to)
                    .map(|p| p.label.clone())
                    .unwrap_or_else(|| rel.to.leaf_id().to_string());
                outbound.push(SpecContractLink {
                    peer_path: rel.to.as_str().to_string(),
                    peer_label,
                    label: rel.label.clone(),
                    protocol: rel.protocol.clone(),
                });
            } else if to_matches && !from_matches {
                let peer_label = workspace
                    .entity(&rel.from)
                    .map(|p| p.label.clone())
                    .unwrap_or_else(|| rel.from.leaf_id().to_string());
                inbound.push(SpecContractLink {
                    peer_path: rel.from.as_str().to_string(),
                    peer_label,
                    label: rel.label.clone(),
                    protocol: rel.protocol.clone(),
                });
            }
        }

        let mut behaviors = Vec::new();
        for flow in workspace.flows() {
            for step in &flow.steps {
                let mut actions = Vec::new();
                for op in &step.operations {
                    match op {
                        FlowOperation::SendPacket {
                            from, to, payload, ..
                        } => {
                            if from.is_same_or_descendant_of(&entity.path) {
                                actions.push(format!("send -> {}: {}", to.as_str(), payload));
                            }
                            if to.is_same_or_descendant_of(&entity.path) {
                                actions.push(format!("recv <- {}: {}", from.as_str(), payload));
                            }
                        }
                        FlowOperation::MutateNode {
                            target: mut_target,
                            badge,
                            ..
                        } if mut_target.is_same_or_descendant_of(&entity.path) => {
                            if let Some(b) = badge {
                                actions.push(format!("state -> {b}"));
                            }
                        }
                        _ => {}
                    }
                }
                if !actions.is_empty() {
                    let mut inspect_invariants = Vec::new();
                    for grp in &step.inspect_groups {
                        for (k, v) in &grp.entries {
                            inspect_invariants.push((k.clone(), v.clone()));
                        }
                    }
                    behaviors.push(SpecFlowBehavior {
                        flow_id: flow.id.clone(),
                        flow_title: flow.title.clone(),
                        step_title: step.title.clone(),
                        explain: step.explain.clone(),
                        actions,
                        inspect_invariants,
                    });
                }
            }
        }

        specs.push(EntityCodeSpec {
            path: entity.path.as_str().to_string(),
            label: entity.label.clone(),
            kind: entity.kind.badge_label().to_string(),
            level: format!("{:?}", entity.level),
            status: entity.status.slug().to_string(),
            tech: entity.tech.clone(),
            source: entity.source.as_ref().map(|s| s.display_compact()),
            description: entity.description.clone(),
            notes: entity.notes.clone(),
            todos: entity.todos.clone(),
            inbound_contracts: inbound,
            outbound_contracts: outbound,
            flow_behaviors: behaviors,
        });
    }

    Ok(ArchitectureSpecReport {
        workspace_title: workspace.title.clone(),
        purpose: workspace.purpose.slug().to_string(),
        workspace_notes: workspace.notes.clone(),
        target_scope: target.map(|t| t.as_str().to_string()),
        entities: specs,
    })
}

fn format_architecture_spec_markdown(report: &ArchitectureSpecReport) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "# Architecture Spec: {} [{}]\n\n",
        report.workspace_title, report.purpose
    ));
    if let Some(ref notes) = report.workspace_notes {
        out.push_str(notes);
        out.push_str("\n\n");
    }
    for entity in &report.entities {
        out.push_str(&format!(
            "## {} (`{}` · {} · {})\n",
            entity.label, entity.path, entity.kind, entity.status
        ));
        if let Some(ref tech) = entity.tech {
            out.push_str(&format!("- Tech: `{tech}`\n"));
        }
        if let Some(ref src) = entity.source {
            out.push_str(&format!("- Source: `{src}`\n"));
        } else {
            out.push_str("- Source: _unlinked (ready to scaffold)_\n");
        }
        if let Some(ref desc) = entity.description {
            out.push_str(&format!("- Role: {desc}\n"));
        }
        if !entity.inbound_contracts.is_empty() {
            out.push_str("- Inbound:\n");
            for link in &entity.inbound_contracts {
                let proto = link
                    .protocol
                    .as_deref()
                    .map(|p| format!(" [{p}]"))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "  - `{}` ({}) -> `{}`{proto}\n",
                    link.peer_path, link.peer_label, link.label
                ));
            }
        }
        if !entity.outbound_contracts.is_empty() {
            out.push_str("- Outbound:\n");
            for link in &entity.outbound_contracts {
                let proto = link
                    .protocol
                    .as_deref()
                    .map(|p| format!(" [{p}]"))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "  - `{}` ({}) -> `{}`{proto}\n",
                    link.peer_path, link.peer_label, link.label
                ));
            }
        }
        if !entity.todos.is_empty() {
            out.push_str("- Todos:\n");
            for todo in &entity.todos {
                out.push_str(&format!("  - {todo}\n"));
            }
        }
        if !entity.flow_behaviors.is_empty() {
            out.push_str("- Flow Behaviors:\n");
            for b in &entity.flow_behaviors {
                out.push_str(&format!(
                    "  - {} / {}: {}\n",
                    b.flow_title,
                    b.step_title,
                    b.actions.join("; ")
                ));
            }
        }
        if let Some(ref notes) = entity.notes {
            out.push_str("\n");
            out.push_str(notes);
            out.push('\n');
        }
        out.push('\n');
    }
    out
}

fn print_c4stage_schema() {
    println!(
        r###"# .vision / .c4stage Grammar (Visioner: C4 Architect, Deep Learn & Code Build)

workspace "Title" [mode: c4] {{
  notes "## Mental Model\nOptional expandable deep-dive notes (open with e)."

  # C1 Root entities: actor (or person/user), external, system
  actor customer "Customer" "Short 1-sentence role description"
  system app "My System" "Core purpose" {{
    # C2 Containers: container, service, webapp, mobile, database, cache, queue, worker, storage
    service api "API" "Handles requests" [tech: "Rust / Axum", status: proposed, source: "src/api.rs:10..42"] {{
      notes "## Under the Hood\nDetailed design notes shown in Deep Dive drawer."
      # C3 Components: component, state, buffer, concept
      component auth "Auth Guard" "Verifies JWTs" [tech: "JWKS"]
    }}
    database db "Primary DB" "Stores domain state" [tech: "PostgreSQL"]
    api -> db "Read/Write" [protocol: "SQL"]
  }}

  customer -> app.api.auth "HTTPS Request" [protocol: "HTTPS"]

  flow happy_path "1. Happy Path" {{
    step "1. Request Arrives" {{
      explain "Concise 1-2 sentence explanation of why this step matters."
      source "src/api.rs:12..48"
      notes "## Trade-offs\nOptional deep dive for this step."
      inspect "State" {{ status: "pending -> verified" }}
      level root
      send customer -> app "POST /v1/orders"
      mutate app [badge: "VERIFIED", accent: emerald]
    }}
  }}
}}

# CLI:
#   visioner scan [repo] [--json] [--diff [rev]] [--emit-vision out.vision]
#   visioner check file.vision --json
#   visioner open file.vision --purpose c4|learn|build --split right [--play]
#   visioner spec file.vision [entity_path] --json
#   visioner purpose c4|learn|build
#   visioner verify file.vision --width 1280 --height 800 --snap out.png"###
    );
}

fn resolve_img2webp_binary() -> Option<PathBuf> {
    for candidate in [
        "/opt/homebrew/bin/img2webp",
        "/usr/local/bin/img2webp",
        "img2webp",
    ] {
        let p = PathBuf::from(candidate);
        if candidate == "img2webp" || p.is_file() {
            if std::process::Command::new(&p)
                .arg("-version")
                .output()
                .is_ok()
            {
                return Some(p);
            }
        }
    }
    None
}

fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let file = File::create(path)?;
    let writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png_writer = encoder.write_header()?;
    png_writer.write_image_data(rgba)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::{merge_and_seed_history_entries, wrap_next_index, wrap_prev_index};

    #[test]
    fn ipc_command_json_round_trip() {
        let cmd = IpcCommand::LoadStage {
            path: "/tmp/visioner/mvcc.c4stage".to_string(),
        };
        let raw = serde_json::to_string(&cmd).unwrap();
        let decoded: IpcCommand = serde_json::from_str(&raw).unwrap();
        assert_eq!(cmd, decoded);
    }

    #[test]
    fn merge_and_seed_preserves_recency_dedupes_filenames_and_prunes_dead_paths() {
        let builtins = vec![
            PathBuf::from("/share/examples/oauth2_pkce.c4stage"),
            PathBuf::from("/share/examples/checkout.c4stage"),
        ];
        let global = vec![
            "/tmp/deleted.c4stage".to_string(),
            "/repo/examples/checkout.c4stage".to_string(),
            "/work/custom_arch.c4stage".to_string(),
        ];
        let legacy = vec!["/repo/examples/checkout.c4stage".to_string()];

        let merged = merge_and_seed_history_entries(global, legacy, &builtins, |p| {
            p != Path::new("/tmp/deleted.c4stage")
        });

        assert_eq!(
            merged,
            vec![
                "/share/examples/oauth2_pkce.c4stage".to_string(),
                "/work/custom_arch.c4stage".to_string(),
                "/repo/examples/checkout.c4stage".to_string(),
            ]
        );
    }

    #[test]
    fn history_index_wraps_around_and_syncs_position_for_active_path() {
        assert_eq!(wrap_prev_index(0, 6), Some(5));
        assert_eq!(wrap_prev_index(3, 6), Some(2));
        assert_eq!(wrap_next_index(5, 6), Some(0));
        assert_eq!(wrap_next_index(2, 6), Some(3));
        assert_eq!(wrap_prev_index(0, 0), None);
        assert_eq!(wrap_next_index(0, 0), None);

        let mut manifest = HistoryManifest::default();
        manifest.entries = vec![
            "/examples/oauth2_pkce.c4stage".to_string(),
            "/examples/postgres_mvcc.c4stage".to_string(),
            "/examples/checkout.c4stage".to_string(),
        ];
        manifest.current_index = 0;

        assert_eq!(
            manifest.position_for_path(Some(Path::new("/examples/postgres_mvcc.c4stage"))),
            Some((2, 3))
        );
        assert_eq!(manifest.current_index, 1);

        assert_eq!(
            manifest.position_for_path(Some(Path::new("/other/checkout.c4stage"))),
            Some((3, 3))
        );
        assert_eq!(manifest.current_index, 2);
    }

    #[test]
    fn active_deck_isolates_current_session_from_collections_until_collection_chosen() {
        use crate::ipc::resolve_active_deck_entries;
        use c4_model::AccentTone;
        use c4_rune_view::catalog_drawer::{StageCatalogEntry, StageCatalogSection, StageDeckKind};

        let p_sess_1 = PathBuf::from("/work/session_checkout.c4stage");
        let p_sess_2 = PathBuf::from("/work/session_auth.c4stage");
        let p_oauth_1 = PathBuf::from("/examples/oauth2_pkce.c4stage");
        let p_oauth_2 = PathBuf::from("/examples/oauth2_device_flow.c4stage");

        let mk = |path: &PathBuf| StageCatalogEntry {
            path: path.clone(),
            title: "T".to_string(),
            file_name: "f.c4stage".to_string(),
            flow_count: 2,
            is_active: false,
            badge: None,
        };

        let sections = vec![
            StageCatalogSection {
                deck: StageDeckKind::CurrentSession,
                title: "Current Session".to_string(),
                short_label: "Session".to_string(),
                accent: AccentTone::Emerald,
                is_builtin_library: false,
                entries: vec![mk(&p_sess_1), mk(&p_sess_2)],
            },
            StageCatalogSection {
                deck: StageDeckKind::Collection("OAuth 2.0 & Identity".to_string()),
                title: "OAuth 2.0 & Identity".to_string(),
                short_label: "OAuth 2.0".to_string(),
                accent: AccentTone::Cyan,
                is_builtin_library: true,
                entries: vec![mk(&p_oauth_1), mk(&p_oauth_2)],
            },
        ];

        let (label, _, paths) =
            resolve_active_deck_entries(&sections, Some(&p_sess_1), None).unwrap();
        assert_eq!(label, "Session");
        assert_eq!(paths, vec![p_sess_1.clone(), p_sess_2.clone()]);

        let (col_label, _, col_paths) = resolve_active_deck_entries(
            &sections,
            Some(&p_oauth_1),
            Some("OAuth 2.0 & Identity"),
        )
        .unwrap();
        assert_eq!(col_label, "OAuth 2.0");
        assert_eq!(col_paths, vec![p_oauth_1, p_oauth_2]);
    }

    #[test]
    fn architecture_spec_report_extracts_proposed_contracts_and_flow_invariants() {
        use c4_model::{
            CanonicalRelationship, EntityLevel, FlowDefinition, FlowStep, InspectGroup,
        };

        let mut ws = C4WorkspaceModel::new("Payments Spec");
        ws.purpose = WorkspacePurpose::Build;
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("customer").unwrap(),
            "Customer",
            EntityLevel::Root,
            EntityKind::Actor,
        ));
        let mut api = C4Entity::new(
            EntityPath::parse("checkout_api").unwrap(),
            "Checkout API",
            EntityLevel::Root,
            EntityKind::Service,
        );
        api.status = EntityLifecycleStatus::Proposed;
        api.tech = Some("Rust / Axum".to_string());
        api.todos.push("Enforce idempotency key".to_string());
        ws.upsert_entity(api);
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("ledger_db").unwrap(),
            "Ledger DB",
            EntityLevel::Root,
            EntityKind::Database,
        ));
        ws.add_relationship(CanonicalRelationship {
            id: "r1".to_string(),
            from: EntityPath::parse("customer").unwrap(),
            to: EntityPath::parse("checkout_api").unwrap(),
            label: "POST /v1/charges".to_string(),
            protocol: Some("HTTPS".to_string()),
        });
        ws.add_relationship(CanonicalRelationship {
            id: "r2".to_string(),
            from: EntityPath::parse("checkout_api").unwrap(),
            to: EntityPath::parse("ledger_db").unwrap(),
            label: "Insert charge".to_string(),
            protocol: Some("SQL".to_string()),
        });
        let mut step = FlowStep::new("1. Authorize");
        step.inspect_groups.push(InspectGroup {
            title: "Charge".to_string(),
            entries: vec![("idempotency".to_string(), "required".to_string())],
        });
        step.operations.push(FlowOperation::SendPacket {
            from: EntityPath::parse("customer").unwrap(),
            to: EntityPath::parse("checkout_api").unwrap(),
            payload: "POST /v1/charges".to_string(),
            parallel_group: None,
        });
        ws.add_flow(FlowDefinition {
            id: "charge".to_string(),
            title: "Charge Flow".to_string(),
            steps: vec![step],
        });

        let target = EntityPath::parse("checkout_api").unwrap();
        let report = build_architecture_spec_report(&ws, Some(&target)).unwrap();
        assert_eq!(report.entities.len(), 1);
        let spec = &report.entities[0];
        assert_eq!(spec.status, "proposed");
        assert_eq!(spec.inbound_contracts.len(), 1);
        assert_eq!(spec.outbound_contracts.len(), 1);
        assert_eq!(spec.flow_behaviors.len(), 1);
        assert_eq!(
            spec.flow_behaviors[0].inspect_invariants,
            vec![("idempotency".to_string(), "required".to_string())]
        );
    }
}
