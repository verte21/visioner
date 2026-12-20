use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Result, bail};
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct RexSessionContext {
    pub session_id: String,
    pub block_id: String,
}

pub fn resolve_rex_binary() -> PathBuf {
    if let Ok(explicit) = env::var("REX_BIN") {
        let p = PathBuf::from(explicit);
        if p.exists() {
            return p;
        }
    }
    if let Ok(dir) = env::var("REX_BIN_DIR") {
        let p = PathBuf::from(dir).join(if cfg!(windows) { "rex.exe" } else { "rex" });
        if p.exists() {
            return p;
        }
    }
    let home = env::var("HOME")
        .or_else(|_| env::var("USERPROFILE"))
        .unwrap_or_default();
    let mut candidates = Vec::new();
    if !home.is_empty() {
        candidates.push(PathBuf::from(&home).join(".local/bin/rex"));
        candidates.push(PathBuf::from(&home).join(".cargo/bin/rex"));
    }
    candidates.push(PathBuf::from("/opt/homebrew/bin/rex"));
    candidates.push(PathBuf::from("/Applications/Rex.app/Contents/Helpers/rex"));
    for c in candidates {
        if c.exists() {
            return c;
        }
    }
    PathBuf::from(if cfg!(windows) { "rex.exe" } else { "rex" })
}

pub fn resolve_rex_config_dir() -> PathBuf {
    if let Ok(explicit) = env::var("REX_CONFIG_DIR") {
        if !explicit.trim().is_empty() {
            return PathBuf::from(explicit);
        }
    }
    if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("rex");
        }
    }
    let home = env::var("HOME")
        .or_else(|_| env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".config").join("rex")
}

pub fn detect_rex_session() -> Option<RexSessionContext> {
    if let (Ok(session_id), Ok(block_id)) = (env::var("REX_SESSION"), env::var("REX_BLOCK")) {
        if !session_id.is_empty() && !block_id.is_empty() {
            return Some(RexSessionContext {
                session_id,
                block_id,
            });
        }
    }
    let rex = resolve_rex_binary();
    let out = Command::new(rex).args(["whoami", "--json"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let parsed: Value = serde_json::from_slice(&out.stdout).ok()?;
    let session_id = parsed.get("session_id")?.as_str()?.to_string();
    let block_id = parsed.get("block_id")?.as_str()?.to_string();
    Some(RexSessionContext {
        session_id,
        block_id,
    })
}

use crate::ipc::{IpcCommand, ViewerEndpointKind, send_ipc_command_for_session};

pub fn active_window_has_stage_block(session_id: &str) -> bool {
    let rex = resolve_rex_binary();
    let Ok(out) = Command::new(&rex)
        .args(["session", "inspect", session_id, "--json"])
        .output()
    else {
        return false;
    };
    let Ok(view) = serde_json::from_slice::<Value>(&out.stdout) else {
        return false;
    };
    let active_win_id = view.get("active_window_id").and_then(|v| v.as_str());
    let Some(windows) = view.get("windows").and_then(|w| w.as_array()) else {
        return false;
    };
    let ipc_alive = send_ipc_command_for_session(
        Some(session_id),
        &IpcCommand::Ping,
        Some(ViewerEndpointKind::Terminal),
    );
    let mut found_live = false;
    for win in windows {
        if let Some(active) = active_win_id
            && win.get("window_id").and_then(|v| v.as_str()) != Some(active)
        {
            continue;
        }
        let Some(layers) = win.get("layers").and_then(|l| l.as_array()) else {
            continue;
        };
        for layer in layers {
            let is_tiled = layer.get("kind").and_then(|k| k.as_str()) == Some("tiled");
            let Some(blocks) = layer.get("blocks").and_then(|b| b.as_array()) else {
                continue;
            };
            for blk in blocks {
                let lbl = blk.get("label").and_then(|l| l.as_str());
                if matches!(
                    lbl,
                    Some("visioner-dock" | "visioner-float" | "stage-dock" | "stage-float")
                ) {
                    if ipc_alive {
                        found_live = true;
                    } else if is_tiled {
                        if let Some(bid) = blk.get("block_id").and_then(|v| v.as_str()) {
                            let payload = serde_json::json!({
                                "session_id": session_id,
                                "block_id": bid,
                            })
                            .to_string();
                            let _ = Command::new(&rex)
                                .args(["api", "call", "-s", session_id, "block.close", &payload])
                                .status();
                        }
                    } else if let Some(lid) = layer.get("layer_id").and_then(|v| v.as_str()) {
                        let payload = serde_json::json!({ "layer_id": lid }).to_string();
                        let _ = Command::new(&rex)
                            .args([
                                "api",
                                "call",
                                "-s",
                                session_id,
                                "session.close_layer",
                                &payload,
                            ])
                            .status();
                    }
                }
            }
        }
    }
    found_live
}

pub fn open_rex_split(
    split_dir: &str,
    size_ratio: f32,
    stage_path: Option<&Path>,
    follow_latest: bool,
    autoplay: bool,
    purpose: Option<&str>,
) -> Result<()> {
    let Some(ctx) = detect_rex_session() else {
        bail!("not inside an active Rex session");
    };
    if active_window_has_stage_block(&ctx.session_id) {
        return Ok(());
    }
    let rex_split = match split_dir {
        "left" => "left",
        "up" | "above" => "above",
        "down" | "below" => "below",
        _ => "right",
    };
    let exe = env::current_exe()?;
    let pct = ((size_ratio.clamp(0.2, 0.95)) * 100.0).round() as u32;

    let mut args = vec![
        "split".to_string(),
        "-s".to_string(),
        ctx.session_id.clone(),
        "-b".to_string(),
        ctx.block_id.clone(),
        format!("--split={rex_split}"),
        format!("--ratio={pct}"),
        "--label=visioner-dock".to_string(),
        "--focus=false".to_string(),
        "--shell=none".to_string(),
        "--".to_string(),
        exe.display().to_string(),
        "ui".to_string(),
        "--mode".to_string(),
        "split".to_string(),
        "--session".to_string(),
        ctx.session_id,
        "--source-block".to_string(),
        ctx.block_id,
    ];
    if follow_latest {
        args.push("--follow-latest".to_string());
    }
    if autoplay {
        args.push("--play".to_string());
    }
    if let Some(p) = purpose {
        args.push("--purpose".to_string());
        args.push(p.to_string());
    }
    if let Some(p) = stage_path {
        args.push("--path".to_string());
        args.push(p.display().to_string());
    }

    let status = Command::new(resolve_rex_binary()).args(&args).status()?;
    if !status.success() {
        bail!("rex split exited with status {status}");
    }
    Ok(())
}

pub fn close_rex_stage_pane(session_id: &str, mode: &str, source_block: Option<&str>) {
    let rex = resolve_rex_binary();
    if let Some(src) = source_block.filter(|s| !s.is_empty()) {
        let focus_payload = serde_json::json!({
            "session_id": session_id,
            "block_id": src,
        })
        .to_string();
        let _ = Command::new(&rex)
            .args(["api", "call", "-s", session_id, "block.focus", &focus_payload])
            .status();
    }

    let Ok(self_block) = env::var("REX_BLOCK") else {
        return;
    };
    if self_block.is_empty() {
        return;
    }

    if mode == "float" {
        let Ok(out) = Command::new(&rex)
            .args(["session", "inspect", session_id, "--json"])
            .output()
        else {
            return;
        };
        let Ok(view) = serde_json::from_slice::<Value>(&out.stdout) else {
            return;
        };
        let Some(windows) = view.get("windows").and_then(|w| w.as_array()) else {
            return;
        };
        for win in windows {
            let Some(layers) = win.get("layers").and_then(|l| l.as_array()) else {
                continue;
            };
            for layer in layers {
                if layer.get("kind").and_then(|k| k.as_str()) == Some("tiled") {
                    continue;
                }
                let Some(blocks) = layer.get("blocks").and_then(|b| b.as_array()) else {
                    continue;
                };
                if blocks
                    .iter()
                    .any(|b| b.get("block_id").and_then(|id| id.as_str()) == Some(self_block.as_str()))
                {
                    if let Some(layer_id) = layer.get("layer_id").and_then(|id| id.as_str()) {
                        let payload = serde_json::json!({ "layer_id": layer_id }).to_string();
                        let _ = Command::new(&rex)
                            .args([
                                "api",
                                "call",
                                "-s",
                                session_id,
                                "session.close_layer",
                                &payload,
                            ])
                            .status();
                    }
                    return;
                }
            }
        }
    } else if matches!(mode, "dock" | "split") {
        let payload = serde_json::json!({
            "session_id": session_id,
            "block_id": self_block,
        })
        .to_string();
        let _ = Command::new(&rex)
            .args(["api", "call", "-s", session_id, "block.close", &payload])
            .status();
    }
}

fn split_file_and_line(target_with_line: &str) -> (&str, Option<u32>) {
    if let Some((path_part, line_part)) = target_with_line.rsplit_once(':')
        && !path_part.is_empty()
        && let Ok(line) = line_part.parse::<u32>()
    {
        return (path_part, Some(line));
    }
    (target_with_line, None)
}

pub fn open_file_in_editor(target_with_line: &str) {
    let (file_path, line_num) = split_file_and_line(target_with_line);
    if file_path.is_empty()
        || file_path.starts_with('-')
        || !std::fs::metadata(file_path).is_ok_and(|m| m.is_file())
    {
        return;
    }

    if let Ok(editor_raw) = env::var("VISUAL").or_else(|_| env::var("EDITOR")) {
        let parts: Vec<&str> = editor_raw.split_whitespace().collect();
        if let Some((&prog, extra_args)) = parts.split_first() {
            let base = Path::new(prog)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(prog);
            let is_tui = matches!(
                base,
                "vim" | "nvim" | "vi" | "hx" | "helix" | "kak" | "nano" | "emacsclient"
            );
            if is_tui {
                if let Some(ctx) = detect_rex_session() {
                    let mut rex_args = vec![
                        "split".to_string(),
                        "-s".to_string(),
                        ctx.session_id,
                        "-b".to_string(),
                        ctx.block_id,
                        "--split=below".to_string(),
                        "--ratio=45".to_string(),
                        "--focus=true".to_string(),
                        "--shell=none".to_string(),
                        "--".to_string(),
                        prog.to_string(),
                    ];
                    rex_args.extend(extra_args.iter().map(|s| (*s).to_string()));
                    match (base, line_num) {
                        ("hx" | "helix", Some(ln)) => {
                            rex_args.push(format!("{file_path}:{ln}"));
                        }
                        (_, Some(ln)) => {
                            rex_args.push(format!("+{ln}"));
                            rex_args.push("--".to_string());
                            rex_args.push(file_path.to_string());
                        }
                        _ => {
                            rex_args.push("--".to_string());
                            rex_args.push(file_path.to_string());
                        }
                    }
                    if Command::new(resolve_rex_binary())
                        .args(&rex_args)
                        .spawn()
                        .is_ok()
                    {
                        return;
                    }
                }
            } else {
                let mut cmd = Command::new(prog);
                cmd.args(extra_args);
                match (base, line_num) {
                    ("code" | "cursor" | "windsurf" | "codium", Some(ln)) => {
                        cmd.args(["-g", &format!("{file_path}:{ln}")]);
                    }
                    ("zed" | "subl" | "hx" | "helix", Some(ln)) => {
                        cmd.arg(format!("{file_path}:{ln}"));
                    }
                    (_, Some(ln)) => {
                        cmd.arg(format!("+{ln}")).arg("--").arg(file_path);
                    }
                    _ => {
                        cmd.arg("--").arg(file_path);
                    }
                }
                if cmd.spawn().is_ok() {
                    return;
                }
            }
        }
    }

    if Command::new("zed").arg(target_with_line).spawn().is_ok() {
        return;
    }
    if Command::new("code")
        .args(["-g", target_with_line])
        .spawn()
        .is_ok()
    {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").args(["-t", "--", file_path]).spawn();
    }
}
