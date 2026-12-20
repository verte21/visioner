use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use anyhow::Result;
use c4_dsl::load_workspace_from_path;
use c4_layout::Point;
use c4_model::{C4WorkspaceModel, EntityPath, WorkspacePurpose};
use c4_portal_choreography::DirectorCommand;
use c4_rune_view::catalog_drawer::StageDeckKind;
use c4_rune_view::theme::{StageThemeId, set_active_theme};
use c4_rune_view::{StageViewState, render_stage_view};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use rune::{AppSpec, Key, KeyEvent, Waker};

use crate::ipc::{
    HistoryManifest, IpcCommand, IpcListenerGuard, ViewerEndpointKind, ViewerLiveStatus,
    latest_pointer_path_for_session, load_preferred_theme, resolve_initial_stage_path,
    resolve_session_scope, save_preferred_theme, session_state_dir, start_ipc_listener_with_wake,
    write_viewer_status_for_session,
};
use crate::rex_bridge::open_file_in_editor;

static NATIVE_WAKER: Mutex<Option<Waker>> = Mutex::new(None);

fn wake_native_stage() {
    if let Ok(guard) = NATIVE_WAKER.lock()
        && let Some(ref waker) = *guard
    {
        waker();
    }
}

fn setup_native_stage(_view: &mut StageViewState, waker: Waker) {
    if let Ok(mut guard) = NATIVE_WAKER.lock() {
        *guard = Some(waker);
    }
}

struct NativeHostBridge {
    session_scope: String,
    current_path: Option<PathBuf>,
    watched_dir: Option<PathBuf>,
    ipc_rx: Option<Receiver<IpcCommand>>,
    _ipc_guard: Option<IpcListenerGuard>,
    fs_rx: Receiver<()>,
    watcher: Option<RecommendedWatcher>,
    last_frame: Instant,
    history: HistoryManifest,
    last_live_status: Option<ViewerLiveStatus>,
}

thread_local! {
    static NATIVE_HOST: RefCell<Option<NativeHostBridge>> = const { RefCell::new(None) };
}

fn update_watched_parent(watcher: Option<&mut RecommendedWatcher>, watched_dir: &mut Option<PathBuf>, target: &Path) {
    let next_dir = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    if watched_dir.as_ref() == Some(&next_dir) {
        return;
    }
    if let Some(w) = watcher {
        if let Some(prev) = watched_dir.take() {
            let _ = w.unwatch(&prev);
        }
        if w.watch(&next_dir, RecursiveMode::NonRecursive).is_ok() {
            *watched_dir = Some(next_dir);
        }
    }
}

fn reload_into_view(
    view: &mut StageViewState,
    bridge: &mut NativeHostBridge,
    path: PathBuf,
    record_history: bool,
) -> bool {
    let abs = std::fs::canonicalize(&path).unwrap_or(path);
    let Ok(doc) = load_workspace_from_path(&abs) else {
        return false;
    };
    let same_file = bridge.current_path.as_ref() == Some(&abs);
    let root = abs
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    view.load_external_workspace(doc.workspace, root, same_file);
    update_watched_parent(bridge.watcher.as_mut(), &mut bridge.watched_dir, &abs);
    bridge.current_path = Some(abs.clone());
    if record_history {
        let _ = bridge.history.record_latest(&abs);
    }
    view.history_position = bridge
        .history
        .position_for_path(bridge.current_path.as_deref());
    view.catalog = bridge
        .history
        .build_catalog_model(bridge.current_path.as_deref());
    true
}

fn poll_native_stage(view: &mut StageViewState, _clock_s: f64, tx: &mut rune::Tx) -> bool {
    let mut changed = view.expire_banner_if_due();
    let mut should_quit = false;

    NATIVE_HOST.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(bridge) = guard.as_mut() else {
            return;
        };

        let now = Instant::now();
        let dt = now.duration_since(bridge.last_frame).as_secs_f64().min(0.05);
        bridge.last_frame = now;
        view.sync_layout_insets();
        let snap = view.director.advance_clock(dt);
        let live_status = ViewerLiveStatus::from_snapshot(bridge.current_path.as_deref(), &snap);
        if bridge.last_live_status.as_ref() != Some(&live_status) {
            write_viewer_status_for_session(Some(&bridge.session_scope), &live_status);
            bridge.last_live_status = Some(live_status);
        }
        if snap.is_animating {
            changed = true;
        }

        if bridge.fs_rx.try_recv().is_ok() {
            while bridge.fs_rx.try_recv().is_ok() {}
            let mut switched_latest = false;
            if let Ok(raw) =
                std::fs::read_to_string(latest_pointer_path_for_session(Some(&bridge.session_scope)))
            {
                let latest_str = raw.trim();
                if !latest_str.is_empty() {
                    let latest_path =
                        std::fs::canonicalize(latest_str).unwrap_or_else(|_| PathBuf::from(latest_str));
                    if bridge.current_path.as_ref() != Some(&latest_path)
                        && reload_into_view(view, bridge, latest_path, false)
                    {
                        switched_latest = true;
                        changed = true;
                    }
                }
            }
            if !switched_latest
                && let Some(path) = bridge.current_path.clone()
                && reload_into_view(view, bridge, path, false)
            {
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
                    let _ = reload_into_view(view, bridge, PathBuf::from(path), true);
                }
                IpcCommand::Drill { path } => {
                    if let Ok(ep) = EntityPath::parse(&path) {
                        view.code_preview = None;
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
                    view.code_preview = None;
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
                IpcCommand::SetTheme { theme } => {
                    if let Some(parsed) = StageThemeId::parse(&theme) {
                        view.apply_theme(parsed);
                    }
                }
                IpcCommand::SetPurpose { purpose } => {
                    if let Some(parsed) = WorkspacePurpose::parse(&purpose) {
                        view.director
                            .handle_command(DirectorCommand::SetPurpose(parsed));
                    }
                }
                IpcCommand::Ping => {}
            }
        }

        if view.request_prev_history {
            view.request_prev_history = false;
            if let Some(prev) = bridge
                .history
                .step_active_deck(bridge.current_path.as_deref(), false)
                && reload_into_view(view, bridge, prev, false)
            {
                changed = true;
            }
        }
        if view.request_next_history {
            view.request_next_history = false;
            if let Some(next) = bridge
                .history
                .step_active_deck(bridge.current_path.as_deref(), true)
                && reload_into_view(view, bridge, next, false)
            {
                changed = true;
            }
        }
        if let Some(load_req) = view.request_load_stage.take() {
            bridge
                .history
                .activate_deck_choice(&load_req.path, &load_req.deck);
            let record_session = load_req.deck == StageDeckKind::CurrentSession;
            if reload_into_view(view, bridge, load_req.path, record_session) {
                changed = true;
            }
        }
        if let Some(next_theme) = view.request_persist_theme.take() {
            save_preferred_theme(next_theme);
        }
        if let Some(target) = view.request_open_editor.take() {
            open_file_in_editor(&target);
        }
        if view.request_quit {
            view.request_quit = false;
            should_quit = true;
        }
    });

    if should_quit {
        tx.quit();
        return true;
    }
    if changed {
        tx.request_poll();
    }
    changed
}

fn handle_native_key(view: &mut StageViewState, ev: &KeyEvent, tx: &mut rune::Tx) -> bool {
    let modal_open = view.is_any_modal_open();
    let plain_mods = !ev.mods.ctrl && !ev.mods.alt && !ev.mods.cmd && !ev.mods.logo;

    if view.show_catalog_drawer {
        return match &ev.key {
            Key::Escape => {
                let _ = view.handle_escape_key();
                true
            }
            Key::Command('q') => {
                tx.quit();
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
                view.toggle_catalog_tab();
                true
            }
            Key::Up => {
                view.move_modal_cursor(-1);
                true
            }
            Key::Down => {
                view.move_modal_cursor(1);
                true
            }
            Key::Text(s) if plain_mods => {
                if s == "/" && view.catalog_filter.is_empty() {
                    view.show_catalog_drawer = false;
                    return true;
                }
                let mut accepted = false;
                for ch in s.chars() {
                    if ch.is_ascii_alphanumeric() || matches!(ch, ' ' | '-' | '_' | '.') {
                        view.handle_catalog_filter_char(ch);
                        accepted = true;
                    }
                }
                accepted
            }
            _ => false,
        };
    }

    match &ev.key {
        Key::Escape => {
            let _ = view.handle_escape_key();
            true
        }
        Key::Command('q') => {
            tx.quit();
            true
        }
        Key::Backspace => {
            view.handle_backspace_key();
            true
        }
        Key::Enter => {
            view.handle_enter_key();
            true
        }
        Key::Up if view.show_theme_picker => {
            view.move_modal_cursor(-2);
            true
        }
        Key::Down if view.show_theme_picker => {
            view.move_modal_cursor(2);
            true
        }
        Key::Left if view.show_theme_picker => {
            view.move_modal_cursor(-1);
            true
        }
        Key::Right if view.show_theme_picker => {
            view.move_modal_cursor(1);
            true
        }
        Key::Up if view.show_catalog_drawer || view.show_flows_popover => {
            view.move_modal_cursor(-1);
            true
        }
        Key::Down if view.show_catalog_drawer || view.show_flows_popover => {
            view.move_modal_cursor(1);
            true
        }
        Key::Right if !modal_open => {
            view.director.handle_command(DirectorCommand::StepNext);
            true
        }
        Key::Left if !modal_open => {
            view.director.handle_command(DirectorCommand::StepPrev);
            true
        }
        Key::Tab if !modal_open => {
            view.director
                .handle_command(DirectorCommand::CycleSelection(ev.mods.shift));
            view.ensure_selected_visible_above_inspector();
            true
        }
        Key::Text(s) => {
            if (s == "B" && !ev.mods.alt && !ev.mods.cmd && !ev.mods.logo)
                || ((s == "b" || s == "B") && ev.mods.ctrl && ev.mods.shift)
            {
                view.toggle_stress_mode();
                return true;
            }
            if s == "F" && !ev.mods.ctrl && !ev.mods.alt && !ev.mods.cmd && !ev.mods.logo {
                view.toggle_flows_popover();
                return true;
            }
            if s == "T" && !ev.mods.ctrl && !ev.mods.alt && !ev.mods.cmd && !ev.mods.logo {
                view.cycle_theme(1);
                return true;
            }
            if !plain_mods {
                return false;
            }
            match s.as_str() {
                "q" => {
                    tx.quit();
                    true
                }
                "g" | "/" => {
                    view.toggle_catalog_drawer();
                    true
                }
                "e" => {
                    view.toggle_notes_drawer();
                    true
                }
                "m" => {
                    view.cycle_purpose();
                    true
                }
                "t" => {
                    view.toggle_theme_picker();
                    true
                }
                "h" if view.show_theme_picker => {
                    view.move_modal_cursor(-1);
                    true
                }
                "l" if view.show_theme_picker => {
                    view.move_modal_cursor(1);
                    true
                }
                "k" if view.show_theme_picker => {
                    view.move_modal_cursor(-2);
                    true
                }
                "j" if view.show_theme_picker => {
                    view.move_modal_cursor(2);
                    true
                }
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" if view.show_theme_picker => {
                    let idx = (s.as_bytes()[0] - b'1') as usize;
                    view.select_theme_by_index(idx);
                    true
                }
                "0" if view.show_theme_picker => {
                    view.select_theme_by_index(9);
                    true
                }
                "k" if view.show_catalog_drawer || view.show_flows_popover => {
                    view.move_modal_cursor(-1);
                    true
                }
                "j" if view.show_catalog_drawer || view.show_flows_popover => {
                    view.move_modal_cursor(1);
                    true
                }
                "f" if view.show_flows_popover => {
                    view.show_flows_popover = false;
                    true
                }
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" if view.show_flows_popover => {
                    let idx = (s.as_bytes()[0] - b'1') as usize;
                    view.launch_flow_from_popover(idx);
                    true
                }
                "c" => {
                    view.handle_code_toggle_key();
                    true
                }
                "o" => {
                    view.trigger_open_selected_in_editor();
                    true
                }
                _ if modal_open => false,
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
                "r" => {
                    view.director.handle_command(DirectorCommand::ReplayStep);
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
                    view.sync_layout_insets();
                    true
                }
                "f" => {
                    view.toggle_flows_popover();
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
                _ => false,
            }
        }
        _ => false,
    }
}

pub fn run_native_gpu_window(
    session_override: Option<String>,
    initial_path: Option<PathBuf>,
    initial_theme: Option<StageThemeId>,
    initial_purpose: Option<WorkspacePurpose>,
    autoplay: bool,
) -> Result<()> {
    let session_scope = resolve_session_scope(session_override.as_deref());
    let mut history = HistoryManifest::load_for_session(Some(&session_scope));
    let explicit_initial_path = initial_path.is_some();
    let resolved_path = initial_path
        .or_else(|| resolve_initial_stage_path(&session_scope, &history))
        .map(|p| std::fs::canonicalize(&p).unwrap_or(p));
    let (workspace, root) = load_or_default(resolved_path.as_deref());
    if explicit_initial_path
        && let Some(ref p) = resolved_path
    {
        let _ = history.record_latest(p);
    }
    let initial_history_position = history.position_for_path(resolved_path.as_deref());
    let initial_catalog = history.build_catalog_model(resolved_path.as_deref());

    let (fs_tx, fs_rx) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        if let Ok(ev) = res {
            let relevant = ev.paths.iter().any(|p| {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                !name.ends_with(".tmp")
                    && !name.ends_with(".sock")
                    && !matches!(
                        name,
                        "status.json" | "history.json" | "session_stages.json" | "preferences.json"
                    )
            });
            if relevant {
                let _ = fs_tx.send(());
                wake_native_stage();
            }
        }
    })
    .ok();

    let mut watched_dir = None;
    if let Some(ref p) = resolved_path {
        update_watched_parent(watcher.as_mut(), &mut watched_dir, p);
    }
    let sess_dir = session_state_dir(Some(&session_scope));
    let _ = std::fs::create_dir_all(&sess_dir);
    if let Some(w) = watcher.as_mut() {
        let _ = w.watch(&sess_dir, RecursiveMode::NonRecursive);
    }

    let (ipc_rx, ipc_guard) = match start_ipc_listener_with_wake(
        Some(&session_scope),
        ViewerEndpointKind::Native,
        wake_native_stage,
    ) {
        Ok((rx, guard)) => (Some(rx), Some(guard)),
        Err(_) => (None, None),
    };

    NATIVE_HOST.with(|cell| {
        *cell.borrow_mut() = Some(NativeHostBridge {
            session_scope,
            current_path: resolved_path,
            watched_dir,
            ipc_rx,
            _ipc_guard: ipc_guard,
            fs_rx,
            watcher,
            last_frame: Instant::now(),
            history,
            last_live_status: None,
        });
    });

    let active_theme = initial_theme.unwrap_or_else(load_preferred_theme);
    set_active_theme(active_theme);
    let mut initial_state = StageViewState::new(workspace, root, (1280.0, 820.0));
    if let Some(purpose) = initial_purpose {
        initial_state
            .director
            .handle_command(DirectorCommand::SetPurpose(purpose));
    }
    initial_state.theme = active_theme;
    initial_state.is_native_window = true;
    initial_state.history_position = initial_history_position;
    initial_state.catalog = initial_catalog;
    if autoplay {
        initial_state
            .director
            .handle_command(DirectorCommand::StartFlow(0));
        initial_state.director.handle_command(DirectorCommand::Play);
        initial_state.sync_layout_insets();
    }

    let mut spec = AppSpec::without_init("visioner", (1280.0, 820.0), render_stage_view);
    spec.fonts = &[
        c4_layout::ROBOTO_REGULAR,
        c4_layout::ROBOTO_BOLD,
        c4_layout::FIRA_CODE_REGULAR,
    ];
    spec.families = ("Roboto", "Fira Code");
    spec.setup = Some(setup_native_stage);
    spec.on_key = Some(handle_native_key);
    spec.poll = Some(poll_native_stage);
    spec.with_state(initial_state).run();

    if let Ok(mut waker_guard) = NATIVE_WAKER.lock() {
        *waker_guard = None;
    }
    NATIVE_HOST.with(|cell| {
        *cell.borrow_mut() = None;
    });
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
    let mut ws = C4WorkspaceModel::new("Visioner Live Companion");
    let welcome = c4_model::C4Entity::new(
        EntityPath::parse("ready").unwrap(),
        "Waiting for Agent Visualization",
        c4_model::EntityLevel::Root,
        c4_model::EntityKind::Concept,
    );
    ws.upsert_entity(welcome);
    (ws, PathBuf::from("."))
}
