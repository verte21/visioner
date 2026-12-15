mod installer;
mod ipc;
mod native_window;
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
use c4_model::EntityPath;
use c4_portal_choreography::DirectorCommand;
use c4_rune_view::{StageViewState, render_snapshot_to_rgba};
use clap::{Parser, Subcommand};

use crate::installer::{install_rex_stage, uninstall_rex_stage};
use crate::ipc::{HistoryManifest, IpcCommand, send_ipc_command};
use crate::native_window::run_native_gpu_window;
use crate::rex_bridge::open_rex_split;
use crate::terminal_ui::{TerminalUiOptions, run_terminal_kitty_ui};

#[derive(Parser)]
#[command(name = "rex-stage", version, about = "Native GPU C4 & Interactive Visual Learning Stage for Rex")]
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
        file: PathBuf,
        #[arg(long)]
        snap: PathBuf,
        #[arg(long, default_value_t = 1280)]
        width: u32,
        #[arg(long, default_value_t = 800)]
        height: u32,
        #[arg(long, default_value_t = 1.0)]
        zoom: f32,
        #[arg(long)]
        step: Option<usize>,
    },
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
        } => {
            let abs = fs::canonicalize(&file).unwrap_or(file);
            let mut history = HistoryManifest::load();
            history.record_latest(&abs)?;

            if send_ipc_command(&IpcCommand::LoadStage {
                path: abs.display().to_string(),
            }) {
                return Ok(());
            }
            if no_spawn {
                return Ok(());
            }
            if native {
                return run_native_gpu_window(Some(abs));
            }
            if let Some(dir) = split {
                return open_rex_split(&dir, size, Some(&abs), true);
            }
            run_terminal_kitty_ui(TerminalUiOptions {
                mode: "tty".to_string(),
                session_id: None,
                initial_path: Some(abs),
                follow_latest: true,
            })
        }
        Commands::Watch {
            split,
            size,
            native,
        } => {
            if native {
                return run_native_gpu_window(None);
            }
            if let Some(dir) = split {
                return open_rex_split(&dir, size, None, true);
            }
            run_terminal_kitty_ui(TerminalUiOptions {
                mode: "tty".to_string(),
                session_id: None,
                initial_path: None,
                follow_latest: true,
            })
        }
        Commands::Ui {
            mode,
            session,
            source_block: _,
            path,
            follow_latest,
            native,
        } => {
            if native {
                return run_native_gpu_window(path);
            }
            run_terminal_kitty_ui(TerminalUiOptions {
                mode,
                session_id: session,
                initial_path: path,
                follow_latest,
            })
        }
        Commands::Drill { entity } => {
            if !send_ipc_command(&IpcCommand::Drill { path: entity }) {
                bail!("no active rex-stage viewer listening");
            }
            Ok(())
        }
        Commands::Ascend { scope } => {
            if !send_ipc_command(&IpcCommand::Ascend { scope }) {
                bail!("no active rex-stage viewer listening");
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
                    let idx = value
                        .as_deref()
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or(1)
                        .saturating_sub(1);
                    IpcCommand::FlowStep { index: idx }
                }
                "switch" => IpcCommand::FlowSwitch {
                    flow_id: value.unwrap_or_default(),
                },
                other => bail!("unknown flow action '{other}'"),
            };
            if !send_ipc_command(&cmd) {
                bail!("no active rex-stage viewer listening");
            }
            Ok(())
        }
        Commands::Focus { targets } => {
            if !send_ipc_command(&IpcCommand::Focus { targets }) {
                bail!("no active rex-stage viewer listening");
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
            snap,
            width,
            height,
            zoom,
            step,
        } => {
            let doc = load_workspace_from_path(&file).map_err(anyhow::Error::msg)?;
            let root = file
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| PathBuf::from("."));
            let mut state = StageViewState::new(doc.workspace, root, (width as f32, height as f32));
            if let Some(step_idx) = step {
                state
                    .director
                    .handle_command(DirectorCommand::JumpToStep(step_idx.saturating_sub(1)));
                for _ in 0..45 {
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
            let rgba = render_snapshot_to_rgba(state, width, height, 1.0)
                .map_err(anyhow::Error::msg)?;
            write_png(&snap, width, height, &rgba)?;
            println!("Saved snapshot: {}", snap.display());
            Ok(())
        }
        Commands::Install => install_rex_stage(),
        Commands::Uninstall => uninstall_rex_stage(),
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
            arrow: _,
            to,
            label,
            protocol,
        } => {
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

    #[test]
    fn ipc_command_json_round_trip() {
        let cmd = IpcCommand::LoadStage {
            path: "/tmp/rex-stage/mvcc.c4stage".to_string(),
        };
        let raw = serde_json::to_string(&cmd).unwrap();
        let decoded: IpcCommand = serde_json::from_str(&raw).unwrap();
        assert_eq!(cmd, decoded);
    }
}
