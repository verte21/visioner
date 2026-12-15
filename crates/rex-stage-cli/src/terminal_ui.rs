use std::io::{self, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::Result;
use c4_dsl::load_workspace_from_path;
use c4_layout::Point;
use c4_model::EntityPath;
use c4_portal_choreography::DirectorCommand;
use c4_rune_view::{StageViewState, render_stage_view};
use crossterm::event::{
    self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use kitty_shm_presenter::{
    AdaptiveKittyPresenter, TerminalGeometry, TerminalSessionGuard, probe_kitty_transport,
};
use notify::{Event as FsEvent, RecursiveMode, Watcher};
use rune::render::{OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{Env, Gpu, Runtime};

use crate::ipc::{HistoryManifest, IpcCommand, start_ipc_listener};
use crate::native_window::load_or_default;
use crate::rex_bridge::{close_rex_self_layer, open_file_in_editor};

pub struct TerminalUiOptions {
    pub mode: String,
    pub session_id: Option<String>,
    pub initial_path: Option<PathBuf>,
    pub follow_latest: bool,
}

pub fn run_terminal_kitty_ui(opts: TerminalUiOptions) -> Result<()> {
    let mut guard = TerminalSessionGuard::enter()?;
    let transport = probe_kitty_transport();
    let mut geometry = TerminalGeometry::query();

    let mut history = HistoryManifest::load();
    let mut current_path = opts.initial_path.clone().or_else(|| {
        if opts.follow_latest {
            history.latest()
        } else {
            None
        }
    });
    if let Some(ref p) = current_path {
        let _ = history.record_latest(p);
    }

    let (workspace, root) = load_or_default(current_path.as_deref());
    let scale = 1.0f32;
    let logical = (
        geometry.width_px as f32 / scale,
        geometry.height_px as f32 / scale,
    );
    let view_state = StageViewState::new(workspace, root, logical);

    let mut rt = Runtime::new(
        view_state,
        render_stage_view,
        logical,
        Env {
            system_dark: true,
            scale,
        },
    );
    let gpu = Gpu::headless();
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let mut offscreen =
        Offscreen::new(&gpu.device, geometry.width_px, geometry.height_px).with_readback(&gpu.device);
    let mut presenter = AdaptiveKittyPresenter::new(transport, geometry);

    let ipc_rx = start_ipc_listener().ok();
    let (fs_tx, fs_rx) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<FsEvent>| {
        if res.is_ok() {
            let _ = fs_tx.send(());
        }
    })
    .ok();
    if let (Some(w), Some(p)) = (watcher.as_mut(), current_path.as_ref()) {
        let _ = w.watch(p, RecursiveMode::NonRecursive);
    }

    let mut last_tick = Instant::now();
    let mut out_buf = Vec::with_capacity(64 * 1024);
    let mut needs_redraw = true;

    loop {
        let now = Instant::now();
        let dt = now.duration_since(last_tick).as_secs_f64().min(0.05);
        last_tick = now;

        if fs_rx.try_recv().is_ok() {
            while fs_rx.try_recv().is_ok() {}
            if let Some(ref p) = current_path {
                if let Ok(doc) = load_workspace_from_path(p) {
                    rt.state
                        .director
                        .handle_command(DirectorCommand::ReloadWorkspace(doc.workspace));
                    needs_redraw = true;
                }
            }
        }

        if let Some(ref rx) = ipc_rx {
            while let Ok(cmd) = rx.try_recv() {
                needs_redraw = true;
                match cmd {
                    IpcCommand::LoadStage { path } => {
                        let next_path = PathBuf::from(path);
                        if let Ok(doc) = load_workspace_from_path(&next_path) {
                            rt.state.workspace_root = next_path
                                .parent()
                                .map(|p| p.to_path_buf())
                                .unwrap_or_else(|| PathBuf::from("."));
                            rt.state
                                .director
                                .handle_command(DirectorCommand::ReloadWorkspace(doc.workspace));
                            current_path = Some(next_path.clone());
                            let _ = history.record_latest(&next_path);
                            if let Some(w) = watcher.as_mut() {
                                let _ = w.watch(&next_path, RecursiveMode::NonRecursive);
                            }
                        }
                    }
                    IpcCommand::Drill { path } => {
                        if let Ok(ep) = EntityPath::parse(&path) {
                            rt.state
                                .director
                                .handle_command(DirectorCommand::DrillInto(ep));
                        }
                    }
                    IpcCommand::Ascend { scope } => {
                        let parsed = scope.and_then(|s| {
                            if s == "root" {
                                None
                            } else {
                                EntityPath::parse(&s).ok()
                            }
                        });
                        rt.state
                            .director
                            .handle_command(DirectorCommand::AscendTo(parsed));
                    }
                    IpcCommand::FlowPlay => {
                        rt.state.director.handle_command(DirectorCommand::Play)
                    }
                    IpcCommand::FlowPause => {
                        rt.state.director.handle_command(DirectorCommand::Pause)
                    }
                    IpcCommand::FlowNext => {
                        rt.state.director.handle_command(DirectorCommand::StepNext)
                    }
                    IpcCommand::FlowPrev => {
                        rt.state.director.handle_command(DirectorCommand::StepPrev)
                    }
                    IpcCommand::FlowStep { index } => {
                        rt.state
                            .director
                            .handle_command(DirectorCommand::JumpToStep(index))
                    }
                    IpcCommand::FlowSwitch { flow_id } => {
                        if let Some(idx) = rt
                            .state
                            .director
                            .workspace()
                            .flows()
                            .iter()
                            .position(|f| f.id == flow_id)
                        {
                            rt.state
                                .director
                                .handle_command(DirectorCommand::SwitchFlow(idx));
                        }
                    }
                    IpcCommand::Focus { targets } => {
                        let parsed: Vec<EntityPath> = targets
                            .iter()
                            .filter_map(|t| EntityPath::parse(t).ok())
                            .collect();
                        rt.state
                            .director
                            .handle_command(DirectorCommand::FocusEntities(parsed));
                    }
                    IpcCommand::Ping => {}
                }
            }
        }

        let snap = rt.state.director.advance_clock(dt);
        if snap.is_animating || needs_redraw {
            rt.frame(dt);
            renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &offscreen, &mut rt);
            let rgba = offscreen.read(&gpu.device);
            out_buf.clear();
            let _ = presenter.present_canvas(geometry.width_px, geometry.height_px, &rgba, &mut out_buf);
            if !out_buf.is_empty() {
                let mut stdout = io::stdout().lock();
                stdout.write_all(&out_buf)?;
                stdout.flush()?;
            }
            needs_redraw = false;
        }

        if rt.state.request_prev_history {
            rt.state.request_prev_history = false;
            if let Some(prev) = history.step_prev() {
                if let Ok(doc) = load_workspace_from_path(&prev) {
                    rt.state
                        .director
                        .handle_command(DirectorCommand::ReloadWorkspace(doc.workspace));
                    current_path = Some(prev);
                    needs_redraw = true;
                }
            }
        }
        if rt.state.request_next_history {
            rt.state.request_next_history = false;
            if let Some(next) = history.step_next() {
                if let Ok(doc) = load_workspace_from_path(&next) {
                    rt.state
                        .director
                        .handle_command(DirectorCommand::ReloadWorkspace(doc.workspace));
                    current_path = Some(next);
                    needs_redraw = true;
                }
            }
        }
        if let Some(target) = rt.state.request_open_editor.take() {
            open_file_in_editor(&target);
        }
        if rt.state.request_native_toggle {
            rt.state.request_native_toggle = false;
            if let Ok(exe) = std::env::current_exe() {
                let mut cmd = Command::new(exe);
                cmd.args(["ui", "--native"]);
                if let Some(ref p) = current_path {
                    cmd.args(["--path", &p.display().to_string()]);
                }
                let _ = cmd.spawn();
                rt.state.status_banner = Some("Popped out 120 Hz Native GPU window".to_string());
                needs_redraw = true;
            }
        }
        if rt.state.request_quit {
            break;
        }

        let poll_timeout = if snap.is_animating {
            Duration::from_millis(16)
        } else {
            Duration::from_millis(180)
        };

        if event::poll(poll_timeout)? {
            match event::read()? {
                Event::Resize(_, _) => {
                    geometry = TerminalGeometry::query();
                    let logical = (
                        geometry.width_px as f32 / scale,
                        geometry.height_px as f32 / scale,
                    );
                    rt.state.viewport = logical;
                    rt.state.director.set_viewport(logical.0, logical.1);
                    offscreen =
                        Offscreen::new(&gpu.device, geometry.width_px, geometry.height_px)
                            .with_readback(&gpu.device);
                    presenter.set_geometry(geometry);
                    needs_redraw = true;
                }
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    needs_redraw = true;
                    match key.code {
                        KeyCode::Char('q') | KeyCode::Esc => break,
                        KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => break,
                        KeyCode::Char(' ') => {
                            rt.state.director.handle_command(DirectorCommand::TogglePlay)
                        }
                        KeyCode::Right | KeyCode::Char('l') => {
                            rt.state.director.handle_command(DirectorCommand::StepNext)
                        }
                        KeyCode::Left | KeyCode::Char('h') => {
                            rt.state.director.handle_command(DirectorCommand::StepPrev)
                        }
                        KeyCode::Char(c @ '1'..='9') => {
                            let idx = (c as usize) - ('1' as usize);
                            rt.state
                                .director
                                .handle_command(DirectorCommand::JumpToStep(idx));
                        }
                        KeyCode::Tab => rt.state.director.handle_command(
                            DirectorCommand::CycleSelection(key.modifiers.contains(KeyModifiers::SHIFT)),
                        ),
                        KeyCode::BackTab => rt
                            .state
                            .director
                            .handle_command(DirectorCommand::CycleSelection(true)),
                        KeyCode::Enter => rt.state.handle_enter_key(),
                        KeyCode::Backspace => rt.state.handle_backspace_key(),
                        KeyCode::Char('+') | KeyCode::Char('=') => {
                            let center = Point::new(rt.state.viewport.0 * 0.5, rt.state.viewport.1 * 0.5);
                            rt.state.director.handle_command(DirectorCommand::ZoomAround {
                                factor: 1.22,
                                cursor_screen: center,
                            });
                        }
                        KeyCode::Char('-') => {
                            let center = Point::new(rt.state.viewport.0 * 0.5, rt.state.viewport.1 * 0.5);
                            rt.state.director.handle_command(DirectorCommand::ZoomAround {
                                factor: 0.82,
                                cursor_screen: center,
                            });
                        }
                        KeyCode::Char('0') => {
                            rt.state.director.handle_command(DirectorCommand::FitViewport)
                        }
                        KeyCode::Char('s') => {
                            rt.state.director.handle_command(DirectorCommand::CycleSpeed)
                        }
                        KeyCode::Char('i') => {
                            rt.state.show_explain_card = !rt.state.show_explain_card
                        }
                        KeyCode::Char('f') => {
                            rt.state.director.handle_command(DirectorCommand::CycleFlow)
                        }
                        KeyCode::Char('[') => rt.state.request_prev_history = true,
                        KeyCode::Char(']') => rt.state.request_next_history = true,
                        KeyCode::Char('o') => rt.state.trigger_open_selected_in_editor(),
                        KeyCode::Char('w') => rt.state.request_native_toggle = true,
                        _ => {}
                    }
                }
                Event::Mouse(mouse) => {
                    let px_x = (mouse.column as f32) * geometry.cell_width_px as f32;
                    let px_y = (mouse.row as f32) * geometry.cell_height_px as f32;
                    let pt = Point::new(px_x, px_y);
                    match mouse.kind {
                        MouseEventKind::Moved => {
                            rt.pointer_move(px_x, px_y);
                            let hovered = rt.state.director.hit_test_node(pt);
                            rt.state
                                .director
                                .handle_command(DirectorCommand::HoverNode(hovered));
                            needs_redraw = true;
                        }
                        MouseEventKind::Down(MouseButton::Left) => {
                            rt.pointer_down(px_x, px_y);
                            if rt.state.director.hit_test_node(pt).is_none() {
                                rt.state.dragging_canvas = true;
                                rt.state.last_drag_point = Some(pt);
                            }
                            needs_redraw = true;
                        }
                        MouseEventKind::Drag(MouseButton::Left) => {
                            if rt.state.dragging_canvas {
                                if let Some(prev) = rt.state.last_drag_point {
                                    rt.state.director.handle_command(DirectorCommand::PanBy {
                                        dx: pt.x - prev.x,
                                        dy: pt.y - prev.y,
                                    });
                                }
                                rt.state.last_drag_point = Some(pt);
                                needs_redraw = true;
                            }
                        }
                        MouseEventKind::Up(MouseButton::Left) => {
                            rt.pointer_up(px_x, px_y);
                            rt.state.dragging_canvas = false;
                            rt.state.last_drag_point = None;
                            needs_redraw = true;
                        }
                        MouseEventKind::ScrollUp => {
                            rt.state.director.handle_command(DirectorCommand::ZoomAround {
                                factor: 1.16,
                                cursor_screen: pt,
                            });
                            needs_redraw = true;
                        }
                        MouseEventKind::ScrollDown => {
                            rt.state.director.handle_command(DirectorCommand::ZoomAround {
                                factor: 0.86,
                                cursor_screen: pt,
                            });
                            needs_redraw = true;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    guard.leave();
    if opts.mode == "float" {
        if let Some(ref sid) = opts.session_id {
            close_rex_self_layer(sid);
        }
    }
    Ok(())
}
