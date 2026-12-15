use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use anyhow::Result;

use crate::rex_bridge::{resolve_rex_binary, resolve_rex_config_dir};

const STAGE_LUA: &str = include_str!("../../../lua/stage.lua");
const SKILL_MD: &str = include_str!("../../../skill/SKILL.md");

pub fn install_rex_stage() -> Result<()> {
    let home = env::var("HOME")
        .or_else(|_| env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());

    let bin_dir = if cfg!(windows) {
        PathBuf::from(&home).join(".cargo").join("bin")
    } else {
        PathBuf::from(&home).join(".local").join("bin")
    };
    fs::create_dir_all(&bin_dir)?;

    let current_exe = env::current_exe()?;
    let target_bin = bin_dir.join(if cfg!(windows) {
        "rex-stage.exe"
    } else {
        "rex-stage"
    });
    if current_exe != target_bin {
        let _ = fs::copy(&current_exe, &target_bin);
    }

    let rex_dir = resolve_rex_config_dir();
    fs::create_dir_all(&rex_dir)?;
    let stage_lua_path = rex_dir.join("stage.lua");
    fs::write(&stage_lua_path, STAGE_LUA)?;

    let init_lua_path = rex_dir.join("init.lua");
    let require_line = "pcall(function() require(\"stage\") end)";
    let existing = fs::read_to_string(&init_lua_path).unwrap_or_default();
    if !existing.contains("require(\"stage\")") && !existing.contains("require('stage')") {
        let mut updated = existing;
        if !updated.is_empty() && !updated.ends_with('\n') {
            updated.push('\n');
        }
        updated.push_str(require_line);
        updated.push('\n');
        fs::write(&init_lua_path, updated)?;
    }

    let skill_dir = PathBuf::from(&home)
        .join(".agents")
        .join("skills")
        .join("rex-stage");
    fs::create_dir_all(&skill_dir)?;
    fs::write(skill_dir.join("SKILL.md"), SKILL_MD)?;

    let rex = resolve_rex_binary();
    let _ = Command::new(&rex)
        .args(["config", "check", &init_lua_path.display().to_string()])
        .status();
    let _ = Command::new(&rex).args(["config", "reload"]).status();

    println!("Installed rex-stage:");
    println!("  binary: {}", target_bin.display());
    println!("  rex lua: {}", stage_lua_path.display());
    println!("  agent skill: {}", skill_dir.join("SKILL.md").display());
    Ok(())
}

pub fn uninstall_rex_stage() -> Result<()> {
    let home = env::var("HOME")
        .or_else(|_| env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());

    let rex_dir = resolve_rex_config_dir();
    let stage_lua = rex_dir.join("stage.lua");
    if stage_lua.exists() {
        let _ = fs::remove_file(&stage_lua);
    }

    let skill_file = PathBuf::from(&home)
        .join(".agents")
        .join("skills")
        .join("rex-stage")
        .join("SKILL.md");
    if skill_file.exists() {
        let _ = fs::remove_file(&skill_file);
    }
    println!("Uninstalled rex-stage Lua plugin and agent skill.");
    Ok(())
}
