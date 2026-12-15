use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use anyhow::Result;
use c4_dsl::load_workspace_from_path;
use c4_layout::Point;
use c4_model::{C4WorkspaceModel, EntityPath};
use c4_portal_choreography::DirectorCommand;
use c4_rune_view::{StageViewState, render_stage_view};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use rune::{AppSpec, Key, KeyEvent};

use crate::ipc::{HistoryManifest, IpcCommand, start_ipc_listener};
use crate::rex_bridge::open_file_in_editor;

struct NativeHostBridge {
    current_path: Option<PathBuf>,
    ipc_rx: Option<Receiver<IpcCommand>>,
    fs_rx: Receiver<()>,
    _watcher: Option<RecommendedWatcher>,
    last_frame: Instant,
    history: HistoryManifest,
}

thread_local! {
    static NATIVE_HOST: RefCell<Option<NativeHostBridge>> = const { RefCell::new(None) };
}

fn reload_into_view(view: &mut StageViewState, bridge: &mut NativeHostBridge, path: PathBuf) {
    if let Ok(doc) = load_workspace_from_path(&path) {
        view.workspace_root = path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        view.director
            .handle_command(DirectorCommand::ReloadWorkspace(doc.workspace));
        bridge.current_path = Some(path.clone());
        let _ = bridge.history.record_latest(&path);
        if let Some(w) = bridge._watcher.as_mut() {
            let _ = w.watch(&path, RecursiveMode::NonRecursive);
        }
    }
}

fn poll_native_stage(view: &mut StageViewState, _clock_s: f64, tx: &mut rune::Tx) -> bool {
    let mut changed = false;
    NATIVE_HOST.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(bridge) = guard.as_mut() else {
            return;
        };

        let now = Instant::now();
        let dt = now.duration_since(bridge.last_frame).as_secs_f64().min(0.05);
        bridge.last_frame = now;
        let snap = view.director.advance_clock(dt);
        if snap.is_animating {
            changed = true;
        }

        if bridge.fs_rx.try_recv().is_ok() {
            while bridge.fs_rx.try_recv().is_ok() {}
            if let Some(path) = bridge.current_path.clone() {
                reload_into_view(view, bridge, path);
                changed = true;
            }
        }

        let mut pending_cmds = Vec::new();
        if let Some(ref rx) = bridge.ipc_rx {
            while let Ok(cmd) = rx.try_recv() {
                pending_cmds.push(cmd);
            }
        }
        for cmd in pending_cmds {
            changed = true;
            match cmd {
                IpcCommand::LoadStage { path } => {
                    reload_into_view(view, bridge, PathBuf::from(path))
                }
                IpcCommand::Drill { path } => {
                    if let Ok(ep) = EntityPath::parse(&path) {
                        view.director.handle_command(DirectorCommand::DrillInto(ep));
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
                    view.director
                        .handle_command(DirectorCommand::AscendTo(parsed));
                }
                IpcCommand::FlowPlay => view.director.handle_command(DirectorCommand::Play),
                IpcCommand::FlowPause => view.director.handle_command(DirectorCommand::Pause),
                IpcCommand::FlowNext => view.director.handle_command(DirectorCommand::StepNext),
                IpcCommand::FlowPrev => view.director.handle_command(DirectorCommand::StepPrev),
                IpcCommand::FlowStep { index } => {
                    view.director
                        .handle_command(DirectorCommand::JumpToStep(index))
                }
                IpcCommand::FlowSwitch { flow_id } => {
                    if let Some(idx) = view
                        .director
                        .workspace()
                        .flows()
                        .iter()
                        .position(|f| f.id == flow_id)
                    {
                        view.director
                            .handle_command(DirectorCommand::SwitchFlow(idx));
                    }
                }
                IpcCommand::Focus { targets } => {
                    let parsed: Vec<EntityPath> = targets
                        .iter()
                        .filter_map(|t| EntityPath::parse(t).ok())
                        .collect();
                    view.director
                        .handle_command(DirectorCommand::FocusEntities(parsed));
                }
                IpcCommand::Ping => {}
            }
        }

        if view.request_prev_history {
            view.request_prev_history = false;
            if let Some(prev) = bridge.history.step_prev() {
                reload_into_view(view, bridge, prev);
                changed = true;
            }
        }
        if view.request_next_history {
            view.request_next_history = false;
            if let Some(next) = bridge.history.step_next() {
                reload_into_view(view, bridge, next);
                changed = true;
            }
        }
        if let Some(target) = view.request_open_editor.take() {
            open_file_in_editor(&target);
        }
        if view.request_quit {
            std::process::exit(0);
        }
    });

    if changed {
        tx.request_poll();
    }
    changed
}

fn handle_native_key(view: &mut StageViewState, ev: &KeyEvent, _: &mut rune::Tx) -> bool {
    match &ev.key {
        Key::Right => {
            view.director.handle_command(DirectorCommand::StepNext);
            true
        }
        Key::Left => {
            view.director.handle_command(DirectorCommand::StepPrev);
            true
        }
        Key::Enter => {
            view.handle_enter_key();
            true
        }
        Key::Backspace => {
            view.handle_backspace_key();
            true
        }
        Key::Tab => {
            view.director
                .handle_command(DirectorCommand::CycleSelection(ev.mods.shift));
            true
        }
        Key::Escape | Key::Command('q') => {
            std::process::exit(0);
        }
        Key::Text(s) => match s.as_str() {
            " " => {
                view.director.handle_command(DirectorCommand::TogglePlay);
                true
            }
            "l" => {
                view.director.handle_command(DirectorCommand::StepNext);
                true
            }
            "h" => {
                view.director.handle_command(DirectorCommand::StepPrev);
                true
            }
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => {
                let idx = (s.as_bytes()[0] - b'1') as usize;
                view.director
                    .handle_command(DirectorCommand::JumpToStep(idx));
                true
            }
            "+" | "=" => {
                let center = Point::new(view.viewport.0 * 0.5, view.viewport.1 * 0.5);
                view.director.handle_command(DirectorCommand::ZoomAround {
                    factor: 1.22,
                    cursor_screen: center,
                });
                true
            }
            "-" => {
                let center = Point::new(view.viewport.0 * 0.5, view.viewport.1 * 0.5);
                view.director.handle_command(DirectorCommand::ZoomAround {
                    factor: 0.82,
                    cursor_screen: center,
                });
                true
            }
            "0" => {
                view.director.handle_command(DirectorCommand::FitViewport);
                true
            }
            "s" => {
                view.director.handle_command(DirectorCommand::CycleSpeed);
                true
            }
            "i" => {
                view.show_explain_card = !view.show_explain_card;
                true
            }
            "f" => {
                view.director.handle_command(DirectorCommand::CycleFlow);
                true
            }
            "[" => {
                view.request_prev_history = true;
                true
            }
            "]" => {
                view.request_next_history = true;
                true
            }
            "o" => {
                view.trigger_open_selected_in_editor();
                true
            }
            "q" => std::process::exit(0),
            _ => false,
        },
        _ => false,
    }
}

pub fn run_native_gpu_window(initial_path: Option<PathBuf>) -> Result<()> {
    let mut history = HistoryManifest::load();
    let resolved_path = initial_path.or_else(|| history.latest());
    let (workspace, root) = load_or_default(resolved_path.as_deref());
    if let Some(ref p) = resolved_path {
        let _ = history.record_latest(p);
    }

    let (fs_tx, fs_rx) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        if res.is_ok() {
            let _ = fs_tx.send(());
        }
    })
    .ok();
    if let (Some(w), Some(p)) = (watcher.as_mut(), resolved_path.as_ref()) {
        let _ = w.watch(p, RecursiveMode::NonRecursive);
    }

    let ipc_rx = start_ipc_listener().ok();
    NATIVE_HOST.with(|cell| {
        *cell.borrow_mut() = Some(NativeHostBridge {
            current_path: resolved_path,
            ipc_rx,
            fs_rx,
            _watcher: watcher,
            last_frame: Instant::now(),
            history,
        });
    });

    let mut spec = AppSpec::without_init("rex-stage", (1280.0, 820.0), render_stage_view);
    spec.fonts = &[
        c4_layout::ROBOTO_REGULAR,
        c4_layout::ROBOTO_BOLD,
        c4_layout::FIRA_CODE_REGULAR,
    ];
    spec.on_key = Some(handle_native_key);
    spec.poll = Some(poll_native_stage);
    spec.with_state(StageViewState::new(workspace, root, (1280.0, 820.0)))
        .run();
    Ok(())
}

pub fn load_or_default(path: Option<&std::path::Path>) -> (C4WorkspaceModel, PathBuf) {
    if let Some(p) = path {
        if let Ok(doc) = load_workspace_from_path(p) {
            let root = p
                .parent()
                .map(|parent| parent.to_path_buf())
                .unwrap_or_else(|| PathBuf::from("."));
            return (doc.workspace, root);
        }
    }
    let mut ws = C4WorkspaceModel::new("rex-stage Live Companion");
    let welcome = c4_model::C4Entity::new(
        EntityPath::parse("ready").unwrap(),
        "Waiting for Agent Visualization",
        c4_model::EntityLevel::Root,
        c4_model::EntityKind::Concept,
    );
    ws.upsert_entity(welcome);
    (ws, PathBuf::from("."))
}
