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

pub fn open_rex_split(
    split_dir: &str,
    size_ratio: f32,
    stage_path: Option<&Path>,
    follow_latest: bool,
) -> Result<()> {
    let Some(ctx) = detect_rex_session() else {
        bail!("not inside an active Rex session");
    };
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

pub fn close_rex_self_layer(session_id: &str) {
    let Ok(self_block) = env::var("REX_BLOCK") else {
        return;
    };
    let rex = resolve_rex_binary();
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
                    let payload = format!("{{\"layer_id\":\"{layer_id}\"}}");
                    let _ = Command::new(&rex)
                        .args(["api", "call", "-s", session_id, "session.close_layer", &payload])
                        .status();
                }
                return;
            }
        }
    }
}

pub fn open_file_in_editor(target_with_line: &str) {
    if Command::new("zed").arg(target_with_line).spawn().is_ok() {
        return;
    }
    if let Ok(editor) = env::var("VISUAL").or_else(|_| env::var("EDITOR")) {
        if !editor.trim().is_empty() {
            let _ = Command::new(editor).arg(target_with_line).spawn();
        }
    }
}
