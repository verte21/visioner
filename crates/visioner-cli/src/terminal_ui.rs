use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::Result;
use c4_dsl::load_workspace_from_path;
use c4_layout::Point;
use c4_model::{EntityPath, WorkspacePurpose};
use c4_portal_choreography::DirectorCommand;
use c4_rune_view::catalog_drawer::StageDeckKind;
use c4_rune_view::theme::{StageThemeId, set_active_theme};
use c4_rune_view::{StageViewState, render_stage_view};
use crossterm::event::{
    self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use kitty_shm_presenter::{
    AdaptiveKittyPresenter, TerminalGeometry, TerminalSessionGuard, encode_delete_all,
    probe_terminal_capabilities, set_any_motion_mouse_tracking,
};
use notify::{Event as FsEvent, RecommendedWatcher, RecursiveMode, Watcher};
use rune::render::{Instance, OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{Env, Gpu, PointerButton, Runtime};

use crate::ipc::{
    HistoryManifest, IpcCommand, ViewerEndpointKind, ViewerLiveStatus,
    latest_pointer_path_for_session, load_preferred_theme, resolve_initial_stage_path,
    resolve_session_scope, save_preferred_theme, send_ipc_command_for_session, session_state_dir,
    start_ipc_listener_with_wake, write_viewer_status_for_session,
};
use crate::native_window::load_or_default;
use crate::rex_bridge::{close_rex_visioner_pane, open_file_in_editor};

pub struct TerminalUiOptions {
    pub mode: String,
    pub session_id: Option<String>,
    pub source_block: Option<String>,
    pub initial_path: Option<PathBuf>,
    pub initial_theme: Option<StageThemeId>,
    pub initial_purpose: Option<WorkspacePurpose>,
    pub follow_latest: bool,
    pub autoplay: bool,
}

fn read_latest_pointer(session_scope: &str) -> Option<PathBuf> {
    let raw = fs::read_to_string(latest_pointer_path_for_session(Some(session_scope))).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        let p = PathBuf::from(trimmed);
        if !p.is_file() {
            return None;
        }
        Some(fs::canonicalize(&p).unwrap_or(p))
    }
}

fn update_watched_parent(
    watcher: Option<&mut RecommendedWatcher>,
    watched_dir: &mut Option<PathBuf>,
    target: &Path,
) {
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

fn switch_or_reload_stage_file(
    rt: &mut Runtime<StageViewState>,
    current_path: &mut Option<PathBuf>,
    watcher: Option<&mut RecommendedWatcher>,
    watched_dir: &mut Option<PathBuf>,
    history: &mut HistoryManifest,
    next_path: PathBuf,
    record_history: bool,
) -> bool {
    let abs = fs::canonicalize(&next_path).unwrap_or(next_path);
    let Ok(doc) = load_workspace_from_path(&abs) else {
        return false;
    };
    let same_file = current_path.as_ref() == Some(&abs);
    let root = abs
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    rt.state.load_external_workspace(doc.workspace, root, same_file);
    update_watched_parent(watcher, watched_dir, &abs);
    *current_path = Some(abs.clone());
    if record_history {
        let _ = history.record_latest(&abs);
    }
    rt.state.history_position = history.position_for_path(current_path.as_deref());
    rt.state.catalog = history.build_catalog_model(current_path.as_deref());
    true
}

fn map_mouse_button(btn: MouseButton) -> Option<PointerButton> {
    match btn {
        MouseButton::Left => Some(PointerButton::Primary),
        MouseButton::Middle => Some(PointerButton::Middle),
        MouseButton::Right => Some(PointerButton::Secondary),
    }
}

pub fn run_terminal_kitty_ui(opts: TerminalUiOptions) -> Result<()> {
    let gpu = Gpu::headless();
    let session_scope = resolve_session_scope(opts.session_id.as_deref());

    let mut guard = TerminalSessionGuard::enter()?;
    let caps = probe_terminal_capabilities();
    guard.enable_input_reporting(caps.sgr_pixels)?;
    let mut geometry = TerminalGeometry::query_for_transport(caps.transport);

    let mut history = HistoryManifest::load_for_session(Some(&session_scope));
    let explicit_initial_path = opts.initial_path.is_some();
    let mut current_path = opts
        .initial_path
        .clone()
        .or_else(|| {
            if opts.follow_latest {
                resolve_initial_stage_path(&session_scope, &history)
            } else {
                None
            }
        })
        .map(|p| fs::canonicalize(&p).unwrap_or(p));
    if explicit_initial_path
        && let Some(ref p) = current_path
    {
        let _ = history.record_latest(p);
    }

    let (workspace, root) = load_or_default(current_path.as_deref());
    let logical = (geometry.logical_width, geometry.logical_height);
    let active_theme = opts.initial_theme.unwrap_or_else(load_preferred_theme);
    set_active_theme(active_theme);
    let mut view_state = StageViewState::new(workspace, root, logical);
    if let Some(purpose) = opts.initial_purpose {
        view_state
            .director
            .handle_command(DirectorCommand::SetPurpose(purpose));
    }
    view_state.theme = active_theme;
    view_state.history_position = history.position_for_path(current_path.as_deref());
    view_state.catalog = history.build_catalog_model(current_path.as_deref());
    if opts.autoplay {
        view_state
            .director
            .handle_command(DirectorCommand::StartFlow(0));
        view_state.director.handle_command(DirectorCommand::Play);
        view_state.sync_layout_insets();
    }

    let mut rt = Runtime::new(
        view_state,
        render_stage_view,
        logical,
        Env {
            system_dark: true,
            scale: geometry.render_scale,
        },
    );
    rt.add_font(c4_layout::ROBOTO_REGULAR);
    rt.add_font(c4_layout::ROBOTO_BOLD);
    rt.add_font(c4_layout::FIRA_CODE_REGULAR);
    rt.set_font_families("Roboto", "Fira Code");

    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let mut offscreen =
        Offscreen::new(&gpu.device, geometry.render_width_px, geometry.render_height_px)
            .with_readback(&gpu.device);
    let mut presenter = AdaptiveKittyPresenter::new(caps.transport, geometry);

    let (ipc_rx, _ipc_guard) = match start_ipc_listener_with_wake(
        Some(&session_scope),
        ViewerEndpointKind::Terminal,
        || {},
    ) {
        Ok((rx, g)) => (Some(rx), Some(g)),
        Err(_) => (None, None),
    };

    let (fs_tx, fs_rx) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<FsEvent>| {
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
            }
        }
    })
    .ok();
    let mut watched_dir = None;
    if let Some(ref p) = current_path {
        update_watched_parent(watcher.as_mut(), &mut watched_dir, p);
    }
    if opts.follow_latest {
        let sess_dir = session_state_dir(Some(&session_scope));
        let _ = fs::create_dir_all(&sess_dir);
        if let Some(w) = watcher.as_mut() {
            let _ = w.watch(&sess_dir, RecursiveMode::NonRecursive);
        }
    }

    const MOTION_FRAME_INTERVAL: Duration = Duration::from_millis(16);
    const FLOW_FRAME_INTERVAL: Duration = Duration::from_millis(20);
    const GEOM_POLL_INTERVAL: Duration = Duration::from_millis(250);

    set_any_motion_mouse_tracking(true);

    let mut first_frame = true;
    let mut last_director_tick = Instant::now();
    let mut last_rt_frame_at = Instant::now();
    let mut last_frame_step_at = Instant::now() - FLOW_FRAME_INTERVAL;
    let mut last_geom_check_at = Instant::now();
    let mut resize_dirty = false;
    let mut was_animating = false;
    let mut any_motion_active = opts.autoplay;
    let mut last_countdown_sec: i32 = -1;
    let mut last_live_status: Option<ViewerLiveStatus> = None;
    let mut last_presented_instances_hash: Option<u64> = None;
    let mut out_buf = Vec::with_capacity(256 * 1024);
    let mut needs_redraw = true;
    let mut immediate_input_dirty = false;
    let mut pending_hover_move: Option<(f32, f32)> = None;
    let mut last_dispatched_hover = (-1000.0f32, -1000.0f32);

    loop {
        let now = Instant::now();

        if rt.state.expire_banner_if_due() {
            needs_redraw = true;
        }

        if resize_dirty || last_geom_check_at.elapsed() >= GEOM_POLL_INTERVAL {
            resize_dirty = false;
            last_geom_check_at = now;
            let polled_geom = TerminalGeometry::query_for_transport(caps.transport);
            if polled_geom.geometry_signature() != geometry.geometry_signature() {
                geometry = polled_geom;
                let next_logical = (geometry.logical_width, geometry.logical_height);
                rt.set_viewport(next_logical, geometry.render_scale);
                rt.state.viewport = next_logical;
                rt.state
                    .director
                    .set_viewport(next_logical.0, next_logical.1);
                rt.state.sync_layout_insets();
                offscreen = Offscreen::new(
                    &gpu.device,
                    geometry.render_width_px,
                    geometry.render_height_px,
                )
                .with_readback(&gpu.device);
                presenter.set_geometry(geometry);
                out_buf.clear();
                encode_delete_all(&mut out_buf);
                out_buf.extend_from_slice(b"\x1b[2J\x1b[H");
                let mut stdout = io::stdout().lock();
                let _ = stdout.write_all(&out_buf);
                let _ = stdout.flush();
                last_presented_instances_hash = None;
                needs_redraw = true;
            }
        }

        if fs_rx.try_recv().is_ok() {
            while fs_rx.try_recv().is_ok() {}
            let mut switched_latest = false;
            if opts.follow_latest
                && let Some(latest) = read_latest_pointer(&session_scope)
                && current_path.as_ref() != Some(&latest)
                && switch_or_reload_stage_file(
                    &mut rt,
                    &mut current_path,
                    watcher.as_mut(),
                    &mut watched_dir,
                    &mut history,
                    latest,
                    false,
                )
            {
                switched_latest = true;
                needs_redraw = true;
            }
            if !switched_latest
                && let Some(p) = current_path.clone()
                && switch_or_reload_stage_file(
                    &mut rt,
                    &mut current_path,
                    watcher.as_mut(),
                    &mut watched_dir,
                    &mut history,
                    p,
                    false,
                )
            {
                needs_redraw = true;
            }
        }

        if let Some(ref rx) = ipc_rx {
            while let Ok(cmd) = rx.try_recv() {
                needs_redraw = true;
                match cmd {
                    IpcCommand::LoadStage { path } => {
                        let _ = switch_or_reload_stage_file(
                            &mut rt,
                            &mut current_path,
                            watcher.as_mut(),
                            &mut watched_dir,
                            &mut history,
                            PathBuf::from(path),
                            true,
                        );
                    }
                    IpcCommand::Drill { path } => {
                        if let Ok(ep) = EntityPath::parse(&path) {
                            rt.state.code_preview = None;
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
                        rt.state.code_preview = None;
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
                    IpcCommand::SetTheme { theme } => {
                        if let Some(parsed) = StageThemeId::parse(&theme) {
                            rt.state.apply_theme(parsed);
                        }
                    }
                    IpcCommand::SetPurpose { purpose } => {
                        if let Some(parsed) = WorkspacePurpose::parse(&purpose) {
                            rt.state
                                .director
                                .handle_command(DirectorCommand::SetPurpose(parsed));
                        }
                    }
                    IpcCommand::Ping => {}
                }
            }
        }

        let active_frame_interval = if rt.state.director.is_camera_or_portal_active()
            || rt.animating()
            || immediate_input_dirty
            || pending_hover_move.is_some()
            || needs_redraw
        {
            MOTION_FRAME_INTERVAL
        } else {
            FLOW_FRAME_INTERVAL
        };

        let frame_budget_ready =
            first_frame || last_frame_step_at.elapsed() >= active_frame_interval;
        if frame_budget_ready {
            let tick_now = Instant::now();
            let director_dt = tick_now
                .duration_since(last_director_tick)
                .as_secs_f64()
                .min(0.05);
            last_director_tick = tick_now;
            last_frame_step_at = tick_now;

            let hover_dispatched = if let Some((hx, hy)) = pending_hover_move.take() {
                last_dispatched_hover = (hx, hy);
                rt.pointer_move(hx, hy);
                true
            } else {
                false
            };

            rt.state.sync_layout_insets();
            let snap = rt.state.director.advance_clock(director_dt);
            let live_status = ViewerLiveStatus::from_snapshot(current_path.as_deref(), &snap);
            if last_live_status.as_ref() != Some(&live_status) {
                write_viewer_status_for_session(Some(&session_scope), &live_status);
                last_live_status = Some(live_status);
            }

            any_motion_active = snap.motion_active || rt.animating();
            let cur_countdown_sec = snap.step_remaining_s.ceil() as i32;
            let countdown_ticked = snap.flow_playing
                && !any_motion_active
                && cur_countdown_sec != last_countdown_sec;
            let animation_just_settled = was_animating && !any_motion_active;
            let must_invalidate = first_frame
                || needs_redraw
                || any_motion_active
                || countdown_ticked
                || animation_just_settled;

            if must_invalidate || immediate_input_dirty || hover_dispatched {
                if must_invalidate {
                    rt.invalidate();
                }
                let rt_now = Instant::now();
                let rt_dt = if first_frame {
                    0.0
                } else {
                    rt_now.duration_since(last_rt_frame_at).as_secs_f64().min(0.05)
                };
                last_rt_frame_at = rt_now;
                let still_animating = rt.frame(rt_dt);
                rt.state.sync_layout_insets();
                any_motion_active = snap.motion_active
                    || rt.state.director.has_active_motion()
                    || still_animating;

                let next_instances_hash = hash_runtime_instances(rt.instances());
                let should_present = must_invalidate
                    || immediate_input_dirty
                    || last_presented_instances_hash != Some(next_instances_hash);
                if should_present {
                    renderer.render_runtime_to_offscreen(
                        &gpu.device,
                        &gpu.queue,
                        &offscreen,
                        &mut rt,
                    );
                    let rgba = offscreen.read(&gpu.device);
                    out_buf.clear();
                    let _ = presenter.present_canvas(
                        geometry.render_width_px,
                        geometry.render_height_px,
                        &rgba,
                        &mut out_buf,
                    );
                    if !out_buf.is_empty() {
                        let mut stdout = io::stdout().lock();
                        stdout.write_all(&out_buf)?;
                        stdout.flush()?;
                    }
                    last_presented_instances_hash = Some(next_instances_hash);
                    last_frame_step_at = Instant::now();
                }
                any_motion_active = any_motion_active || rt.animating();
                last_countdown_sec = cur_countdown_sec;
                first_frame = false;
                needs_redraw = false;
                immediate_input_dirty = false;
            }
            was_animating = any_motion_active;
        }

        if rt.state.request_prev_history {
            rt.state.request_prev_history = false;
            if let Some(prev) = history.step_active_deck(current_path.as_deref(), false)
                && switch_or_reload_stage_file(
                    &mut rt,
                    &mut current_path,
                    watcher.as_mut(),
                    &mut watched_dir,
                    &mut history,
                    prev,
                    false,
                )
            {
                needs_redraw = true;
            }
        }
        if rt.state.request_next_history {
            rt.state.request_next_history = false;
            if let Some(next) = history.step_active_deck(current_path.as_deref(), true)
                && switch_or_reload_stage_file(
                    &mut rt,
                    &mut current_path,
                    watcher.as_mut(),
                    &mut watched_dir,
                    &mut history,
                    next,
                    false,
                )
            {
                needs_redraw = true;
            }
        }
        if let Some(load_req) = rt.state.request_load_stage.take() {
            history.activate_deck_choice(&load_req.path, &load_req.deck);
            let record_session = load_req.deck == StageDeckKind::CurrentSession;
            if switch_or_reload_stage_file(
                &mut rt,
                &mut current_path,
                watcher.as_mut(),
                &mut watched_dir,
                &mut history,
                load_req.path,
                record_session,
            ) {
                needs_redraw = true;
            }
        }
        if let Some(next_theme) = rt.state.request_persist_theme.take() {
            save_preferred_theme(next_theme);
        }
        if let Some(target) = rt.state.request_open_editor.take() {
            open_file_in_editor(&target);
        }
        if rt.state.request_native_toggle {
            rt.state.request_native_toggle = false;
            let already_open = if let Some(ref p) = current_path {
                send_ipc_command_for_session(
                    Some(&session_scope),
                    &IpcCommand::LoadStage {
                        path: p.display().to_string(),
                    },
                    Some(ViewerEndpointKind::Native),
                )
            } else {
                send_ipc_command_for_session(
                    Some(&session_scope),
                    &IpcCommand::Ping,
                    Some(ViewerEndpointKind::Native),
                )
            };
            if already_open {
                rt.state.set_transient_banner(
                    "Synced with active 120 Hz Native GPU window",
                    Duration::from_millis(2600),
                );
                needs_redraw = true;
            } else if let Ok(exe) = std::env::current_exe() {
                let mut cmd = Command::new(exe);
                cmd.args(["ui", "--native", "--session", &session_scope]);
                if let Some(ref p) = current_path {
                    cmd.args(["--path", &p.display().to_string()]);
                }
                let _ = cmd.spawn();
                rt.state.set_transient_banner(
                    "Popped out 120 Hz Native GPU window",
                    Duration::from_millis(3200),
                );
                needs_redraw = true;
            }
        }
        if rt.state.request_quit {
            break;
        }

        let frame_wait = active_frame_interval.saturating_sub(last_frame_step_at.elapsed());
        let mut poll_timeout = if first_frame {
            Duration::ZERO
        } else if needs_redraw || immediate_input_dirty || pending_hover_move.is_some() {
            frame_wait
        } else if any_motion_active {
            frame_wait.max(Duration::from_millis(1))
        } else {
            Duration::from_millis(90)
        };
        if let Some(exp) = rt.state.status_banner_expires_at {
            let until_exp = exp
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1));
            poll_timeout = poll_timeout.min(until_exp);
        }

        if event::poll(poll_timeout)? {
            let mut should_quit = false;
            let mut net_scroll_ticks: i32 = 0;
            let mut last_scroll_pt =
                Point::new(rt.state.viewport.0 * 0.5, rt.state.viewport.1 * 0.5);
            let mut latest_drag_pt: Option<(f32, f32)> = None;
            loop {
                match event::read()? {
                    Event::FocusGained => {
                        set_any_motion_mouse_tracking(true);
                    }
                    Event::FocusLost => {
                        pending_hover_move = None;
                        last_dispatched_hover = (-1000.0, -1000.0);
                        if rt.state.director.hovered_node().is_some() {
                            rt.state
                                .director
                                .handle_command(DirectorCommand::HoverNode(None));
                            rt.pointer_move(-1000.0, -1000.0);
                            needs_redraw = true;
                        }
                    }
                    Event::Resize(_, _) => {
                        resize_dirty = true;
                        needs_redraw = true;
                    }
                    Event::Key(key) if key.kind == KeyEventKind::Press => {
                        needs_redraw = true;
                        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
                        let alt = key.modifiers.contains(KeyModifiers::ALT);
                        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
                        let plain = !ctrl && !alt;
                        let modal_open = rt.state.is_any_modal_open();

                        if ctrl && matches!(key.code, KeyCode::Char('c' | 'C')) {
                            should_quit = true;
                            break;
                        }
                        if ctrl && matches!(key.code, KeyCode::Char('h' | 'H')) {
                            rt.state.handle_backspace_key();
                            continue;
                        }

                        if rt.state.show_catalog_drawer {
                            match key.code {
                                KeyCode::Esc => {
                                    let _ = rt.state.handle_escape_key();
                                }
                                KeyCode::Enter => rt.state.handle_enter_key(),
                                KeyCode::Backspace => rt.state.handle_backspace_key(),
                                KeyCode::Tab | KeyCode::BackTab => rt.state.toggle_catalog_tab(),
                                KeyCode::Up => rt.state.move_modal_cursor(-1),
                                KeyCode::Down => rt.state.move_modal_cursor(1),
                                KeyCode::Char('/') if plain && rt.state.catalog_filter.is_empty() => {
                                    rt.state.show_catalog_drawer = false;
                                }
                                KeyCode::Char(c)
                                    if plain
                                        && (c.is_ascii_alphanumeric()
                                            || matches!(c, ' ' | '-' | '_' | '.')) =>
                                {
                                    rt.state.handle_catalog_filter_char(c);
                                }
                                _ => {}
                            }
                            continue;
                        }

                        if matches!(key.code, KeyCode::Char('B')) && !alt
                            || (matches!(key.code, KeyCode::Char('b' | 'B')) && ctrl && shift)
                        {
                            rt.state.toggle_stress_mode();
                            continue;
                        }
                        if matches!(key.code, KeyCode::Char('F')) && !ctrl && !alt {
                            rt.state.toggle_flows_popover();
                            continue;
                        }
                        if matches!(key.code, KeyCode::Char('T')) && !ctrl && !alt {
                            rt.state.cycle_theme(1);
                            continue;
                        }

                        match key.code {
                            KeyCode::Char('q') if plain => {
                                should_quit = true;
                                break;
                            }
                            KeyCode::Esc => {
                                if rt.state.handle_escape_key() && opts.mode == "float" {
                                    should_quit = true;
                                    break;
                                }
                            }
                            KeyCode::Enter => rt.state.handle_enter_key(),
                            KeyCode::Backspace => rt.state.handle_backspace_key(),
                            KeyCode::Char('g') | KeyCode::Char('/') if plain => {
                                rt.state.toggle_catalog_drawer();
                            }
                            KeyCode::Char('e') if plain => rt.state.toggle_notes_drawer(),
                            KeyCode::Char('m') if plain => rt.state.cycle_purpose(),
                            KeyCode::Char('t') if plain => rt.state.toggle_theme_picker(),
                            KeyCode::Left if rt.state.show_theme_picker => {
                                rt.state.move_modal_cursor(-1);
                            }
                            KeyCode::Right if rt.state.show_theme_picker => {
                                rt.state.move_modal_cursor(1);
                            }
                            KeyCode::Up if rt.state.show_theme_picker => {
                                rt.state.move_modal_cursor(-2);
                            }
                            KeyCode::Down if rt.state.show_theme_picker => {
                                rt.state.move_modal_cursor(2);
                            }
                            KeyCode::Char('h') if plain && rt.state.show_theme_picker => {
                                rt.state.move_modal_cursor(-1);
                            }
                            KeyCode::Char('l') if plain && rt.state.show_theme_picker => {
                                rt.state.move_modal_cursor(1);
                            }
                            KeyCode::Char('k') if plain && rt.state.show_theme_picker => {
                                rt.state.move_modal_cursor(-2);
                            }
                            KeyCode::Char('j') if plain && rt.state.show_theme_picker => {
                                rt.state.move_modal_cursor(2);
                            }
                            KeyCode::Char(c @ '1'..='9') if plain && rt.state.show_theme_picker => {
                                let idx = (c as usize) - ('1' as usize);
                                rt.state.select_theme_by_index(idx);
                            }
                            KeyCode::Char('0') if plain && rt.state.show_theme_picker => {
                                rt.state.select_theme_by_index(9);
                            }
                            KeyCode::Up if rt.state.show_catalog_drawer || rt.state.show_flows_popover => {
                                rt.state.move_modal_cursor(-1);
                            }
                            KeyCode::Down if rt.state.show_catalog_drawer || rt.state.show_flows_popover => {
                                rt.state.move_modal_cursor(1);
                            }
                            KeyCode::Char('k')
                                if plain && (rt.state.show_catalog_drawer || rt.state.show_flows_popover) =>
                            {
                                rt.state.move_modal_cursor(-1);
                            }
                            KeyCode::Char('j')
                                if plain && (rt.state.show_catalog_drawer || rt.state.show_flows_popover) =>
                            {
                                rt.state.move_modal_cursor(1);
                            }
                            KeyCode::Char('f') if plain && rt.state.show_flows_popover => {
                                rt.state.show_flows_popover = false;
                            }
                            KeyCode::Char(c @ '1'..='9') if plain && rt.state.show_flows_popover => {
                                let idx = (c as usize) - ('1' as usize);
                                rt.state.launch_flow_from_popover(idx);
                            }
                            KeyCode::Char('c') if plain => rt.state.handle_code_toggle_key(),
                            KeyCode::Char('o') if plain => rt.state.trigger_open_selected_in_editor(),
                            _ if modal_open => {}
                            KeyCode::Char(' ') if plain => {
                                rt.state.director.handle_command(DirectorCommand::TogglePlay)
                            }
                            KeyCode::Right => {
                                rt.state.director.handle_command(DirectorCommand::StepNext)
                            }
                            KeyCode::Char('l') if plain => {
                                rt.state.director.handle_command(DirectorCommand::StepNext)
                            }
                            KeyCode::Left => {
                                rt.state.director.handle_command(DirectorCommand::StepPrev)
                            }
                            KeyCode::Char('h') if plain => {
                                rt.state.director.handle_command(DirectorCommand::StepPrev)
                            }
                            KeyCode::Char('r') if plain => {
                                rt.state.director.handle_command(DirectorCommand::ReplayStep)
                            }
                            KeyCode::Char(c @ '1'..='9') if plain => {
                                let idx = (c as usize) - ('1' as usize);
                                rt.state
                                    .director
                                    .handle_command(DirectorCommand::JumpToStep(idx));
                            }
                            KeyCode::Tab => {
                                rt.state
                                    .director
                                    .handle_command(DirectorCommand::CycleSelection(shift));
                                rt.state.ensure_selected_visible_above_inspector();
                            }
                            KeyCode::BackTab => {
                                rt.state
                                    .director
                                    .handle_command(DirectorCommand::CycleSelection(true));
                                rt.state.ensure_selected_visible_above_inspector();
                            }
                            KeyCode::Char('+') | KeyCode::Char('=') if plain => {
                                rt.state.zoom_step_around_center(1.22);
                            }
                            KeyCode::Char('-') if plain => {
                                rt.state.zoom_step_around_center(0.82);
                            }
                            KeyCode::Char('0') if plain => {
                                rt.state.director.handle_command(DirectorCommand::FitViewport)
                            }
                            KeyCode::Char('s') if plain => {
                                rt.state.director.handle_command(DirectorCommand::CycleSpeed)
                            }
                            KeyCode::Char('i') if plain => {
                                rt.state.show_explain_card = !rt.state.show_explain_card;
                                rt.state.sync_layout_insets();
                            }
                            KeyCode::Char('f') if plain => {
                                rt.state.toggle_flows_popover();
                            }
                            KeyCode::Char('[') if plain => rt.state.request_prev_history = true,
                            KeyCode::Char(']') if plain => rt.state.request_next_history = true,
                            KeyCode::Char('w') if plain => rt.state.request_native_toggle = true,
                            _ => {}
                        }
                    }
                    Event::Mouse(mouse) => {
                        let (px_x, px_y) =
                            geometry.mouse_to_logical(mouse.column, mouse.row, caps.sgr_pixels);
                        let pt = Point::new(px_x, px_y);
                        match mouse.kind {
                            MouseEventKind::Moved => {
                                if (px_x - last_dispatched_hover.0).abs() >= 0.5
                                    || (px_y - last_dispatched_hover.1).abs() >= 0.5
                                {
                                    pending_hover_move = Some((px_x, px_y));
                                }
                            }
                            MouseEventKind::Down(btn) => {
                                if let Some(pbtn) = map_mouse_button(btn) {
                                    pending_hover_move = None;
                                    last_dispatched_hover = (px_x, px_y);
                                    rt.pointer_move(px_x, px_y);
                                    rt.button_down(px_x, px_y, pbtn);
                                    immediate_input_dirty = true;
                                }
                            }
                            MouseEventKind::Drag(btn) => {
                                if map_mouse_button(btn).is_some() {
                                    pending_hover_move = None;
                                    latest_drag_pt = Some((px_x, px_y));
                                }
                            }
                            MouseEventKind::Up(btn) => {
                                if let Some(pbtn) = map_mouse_button(btn) {
                                    if let Some((dx, dy)) = latest_drag_pt.take() {
                                        rt.pointer_move(dx, dy);
                                    }
                                    pending_hover_move = None;
                                    last_dispatched_hover = (px_x, px_y);
                                    rt.pointer_move(px_x, px_y);
                                    rt.button_up(px_x, px_y, pbtn);
                                    immediate_input_dirty = true;
                                }
                            }
                            MouseEventKind::ScrollUp => {
                                net_scroll_ticks += 1;
                                last_scroll_pt = pt;
                            }
                            MouseEventKind::ScrollDown => {
                                net_scroll_ticks -= 1;
                                last_scroll_pt = pt;
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
                if should_quit || !event::poll(Duration::ZERO)? {
                    break;
                }
            }
            if let Some((dx, dy)) = latest_drag_pt {
                last_dispatched_hover = (dx, dy);
                rt.pointer_move(dx, dy);
                immediate_input_dirty = true;
            }
            if net_scroll_ticks != 0 {
                let clamped_ticks = net_scroll_ticks.clamp(-8, 8);
                rt.pointer_move(last_scroll_pt.x, last_scroll_pt.y);
                rt.wheel_event(
                    rune::WheelEvent::new(0.0, clamped_ticks as f32 * 36.0)
                        .at(last_scroll_pt.x, last_scroll_pt.y),
                );
                immediate_input_dirty = true;
            }
            if should_quit {
                break;
            }
        }
    }

    guard.leave();
    if matches!(opts.mode.as_str(), "float" | "dock" | "split")
        && let Some(ref sid) = opts.session_id
    {
        close_rex_visioner_pane(sid, &opts.mode, opts.source_block.as_deref());
    }
    Ok(())
}

pub(crate) fn hash_runtime_instances(instances: &[Instance]) -> u64 {
    #[inline]
    fn mix_u64(hash: &mut u64, val: u64) {
        *hash ^= val;
        *hash = hash.wrapping_mul(0x100000001b3);
    }

    #[inline]
    fn mix_f32x4(hash: &mut u64, arr: [f32; 4]) {
        let lo = (arr[0].to_bits() as u64) | ((arr[1].to_bits() as u64) << 32);
        let hi = (arr[2].to_bits() as u64) | ((arr[3].to_bits() as u64) << 32);
        mix_u64(hash, lo);
        mix_u64(hash, hi);
    }

    let mut hash: u64 = 0xcbf29ce484222325;
    mix_u64(&mut hash, instances.len() as u64);
    for inst in instances {
        mix_f32x4(&mut hash, inst.rect);
        mix_f32x4(&mut hash, inst.radii);
        mix_f32x4(&mut hash, inst.fill);
        mix_f32x4(&mut hash, inst.border);
        mix_f32x4(&mut hash, inst.params);
        mix_f32x4(&mut hash, inst.uv);
        mix_f32x4(&mut hash, inst.clip);
        let fade_lo = (inst.fade[0] as u64) | ((inst.fade[1] as u64) << 32);
        let fade_hi = (inst.fade[2] as u64) | ((inst.fade[3] as u64) << 32);
        mix_u64(&mut hash, fade_lo);
        mix_u64(&mut hash, fade_hi);
    }
    hash
}

#[cfg(test)]
mod tests {
    use c4_model::{C4Entity, C4WorkspaceModel, EntityKind, EntityLevel, EntityPath};

    use super::*;

    #[test]
    fn runtime_instances_hash_changes_only_when_hover_visuals_change() {
        let mut ws = C4WorkspaceModel::new("HoverHash");
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("api").unwrap(),
            "Checkout API",
            EntityLevel::Root,
            EntityKind::Service,
        ));

        let state = StageViewState::new(ws, PathBuf::from("."), (1280.0, 800.0));
        let mut rt = Runtime::new(state, render_stage_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.add_font(c4_layout::ROBOTO_REGULAR);
        rt.add_font(c4_layout::ROBOTO_BOLD);
        rt.add_font(c4_layout::FIRA_CODE_REGULAR);
        rt.set_font_families("Roboto", "Fira Code");
        rt.frame(0.0);

        let initial_hash = hash_runtime_instances(rt.instances());

        rt.pointer_move(8.0, 790.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(hash_runtime_instances(rt.instances()), initial_hash);

        rt.pointer_move(14.0, 790.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(hash_runtime_instances(rt.instances()), initial_hash);

        let (btn_x, btn_y) = rt.find("btn-notes-drawer").expect("btn-notes-drawer rect");
        rt.pointer_move(btn_x, btn_y);
        rt.frame(1.0 / 60.0);
        let hovered_btn_hash = hash_runtime_instances(rt.instances());
        assert_ne!(hovered_btn_hash, initial_hash);

        rt.pointer_move(btn_x + 2.0, btn_y);
        rt.frame(1.0 / 60.0);
        assert_eq!(hash_runtime_instances(rt.instances()), hovered_btn_hash);

        let (card_x, card_y) = rt.find("node-api").expect("node-api rect");
        rt.pointer_move(card_x, card_y);
        rt.frame(1.0 / 60.0);
        let hovered_card_hash = hash_runtime_instances(rt.instances());
        assert_ne!(hovered_card_hash, hovered_btn_hash);
        assert_ne!(hovered_card_hash, initial_hash);
    }
}
