use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use anyhow::Result;

use crate::rex_bridge::{resolve_rex_binary, resolve_rex_config_dir};

const VISIONER_LUA: &str = include_str!("../../../lua/visioner.lua");
const SKILL_MD: &str = include_str!("../../../skill/SKILL.md");

pub const BUILTIN_EXAMPLE_FILES: &[(&str, &str)] = &[
    (
        "oauth2_pkce.c4stage",
        include_str!("../../../examples/oauth2_pkce.c4stage"),
    ),
    (
        "oauth2_device_flow.c4stage",
        include_str!("../../../examples/oauth2_device_flow.c4stage"),
    ),
    (
        "oauth2_m2m_token_exchange.c4stage",
        include_str!("../../../examples/oauth2_m2m_token_exchange.c4stage"),
    ),
    (
        "postgres_mvcc.c4stage",
        include_str!("../../../examples/postgres_mvcc.c4stage"),
    ),
    (
        "ai_agent_rag_platform.c4stage",
        include_str!("../../../examples/ai_agent_rag_platform.c4stage"),
    ),
    (
        "rex_stage_architecture.c4stage",
        include_str!("../../../examples/rex_stage_architecture.c4stage"),
    ),
    (
        "saas_event_platform.c4stage",
        include_str!("../../../examples/saas_event_platform.c4stage"),
    ),
    (
        "checkout.c4stage",
        include_str!("../../../examples/checkout.c4stage"),
    ),
];

const BUILTIN_SAMPLE_SRC_FILES: &[(&str, &str)] = &[
    (
        "checkout_api.rs",
        include_str!("../../../examples/sample_src/checkout_api.rs"),
    ),
    (
        "checkout_service.js",
        include_str!("../../../examples/sample_src/checkout_service.js"),
    ),
    (
        "oauth2_pkce.js",
        include_str!("../../../examples/sample_src/oauth2_pkce.js"),
    ),
    (
        "oauth2_device_flow.js",
        include_str!("../../../examples/sample_src/oauth2_device_flow.js"),
    ),
    (
        "oauth2_m2m_token_exchange.js",
        include_str!("../../../examples/sample_src/oauth2_m2m_token_exchange.js"),
    ),
    (
        "outbox_relay.rs",
        include_str!("../../../examples/sample_src/outbox_relay.rs"),
    ),
    (
        "risk_scorer.rs",
        include_str!("../../../examples/sample_src/risk_scorer.rs"),
    ),
];

pub fn installed_examples_dir() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_DATA_HOME")
        && !xdg.trim().is_empty()
    {
        return PathBuf::from(xdg).join("visioner").join("examples");
    }
    let home = env::var("HOME")
        .or_else(|_| env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join(".local")
        .join("share")
        .join("visioner")
        .join("examples")
}

pub fn write_builtin_examples(overwrite: bool) -> Result<PathBuf> {
    let examples_dir = installed_examples_dir();
    let sample_src_dir = examples_dir.join("sample_src");
    fs::create_dir_all(&sample_src_dir)?;
    for (filename, content) in BUILTIN_EXAMPLE_FILES {
        let target = examples_dir.join(filename);
        if overwrite || !target.is_file() {
            fs::write(&target, content)?;
        }
    }
    for (filename, content) in BUILTIN_SAMPLE_SRC_FILES {
        let target = sample_src_dir.join(filename);
        if overwrite || !target.is_file() {
            fs::write(&target, content)?;
        }
    }
    Ok(examples_dir)
}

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
        "visioner.exe"
    } else {
        "visioner"
    });
    if current_exe != target_bin {
        let staged_bin = bin_dir.join(if cfg!(windows) {
            "visioner.exe.new"
        } else {
            "visioner.new"
        });
        let _ = fs::remove_file(&staged_bin);
        fs::copy(&current_exe, &staged_bin)?;
        #[cfg(windows)]
        {
            let _ = fs::remove_file(&target_bin);
        }
        fs::rename(&staged_bin, &target_bin)?;
    }

    let legacy_bin = bin_dir.join(if cfg!(windows) {
        "rex-stage.exe"
    } else {
        "rex-stage"
    });
    #[cfg(unix)]
    {
        let _ = fs::remove_file(&legacy_bin);
        let _ = std::os::unix::fs::symlink("visioner", &legacy_bin);
    }
    #[cfg(windows)]
    {
        let _ = fs::copy(&target_bin, &legacy_bin);
    }

    let rex_dir = resolve_rex_config_dir();
    fs::create_dir_all(&rex_dir)?;
    let visioner_lua_path = rex_dir.join("visioner.lua");
    if !visioner_lua_path.is_symlink() {
        fs::write(&visioner_lua_path, VISIONER_LUA)?;
    }
    let legacy_stage_lua = rex_dir.join("stage.lua");
    if legacy_stage_lua.exists() || legacy_stage_lua.is_symlink() {
        let _ = fs::remove_file(&legacy_stage_lua);
    }

    let init_lua_path = rex_dir.join("init.lua");
    let require_line = "pcall(function() require(\"visioner\") end)";
    let existing = fs::read_to_string(&init_lua_path).unwrap_or_default();
    let has_visioner = existing.contains("require(\"visioner\")") || existing.contains("require('visioner')");
    let has_legacy = existing.contains("require(\"stage\")") || existing.contains("require('stage')");
    if !has_visioner || has_legacy {
        let mut lines: Vec<String> = existing
            .lines()
            .filter(|line| !line.contains("require(\"stage\")") && !line.contains("require('stage')"))
            .map(ToString::to_string)
            .collect();
        if !has_visioner {
            lines.push(require_line.to_string());
        }
        let mut updated = lines.join("\n");
        if !updated.is_empty() {
            updated.push('\n');
        }
        fs::write(&init_lua_path, updated)?;
    }

    let skill_dir = PathBuf::from(&home)
        .join(".agents")
        .join("skills")
        .join("visioner");
    if !skill_dir.is_symlink() {
        fs::create_dir_all(&skill_dir)?;
        fs::write(skill_dir.join("SKILL.md"), SKILL_MD)?;
    }
    let legacy_skill_dir = PathBuf::from(&home)
        .join(".agents")
        .join("skills")
        .join("rex-stage");
    if legacy_skill_dir.is_symlink() {
        let _ = fs::remove_file(&legacy_skill_dir);
    } else if legacy_skill_dir.is_dir() {
        let _ = fs::remove_dir_all(&legacy_skill_dir);
    }

    let examples_dir = write_builtin_examples(true)?;

    let rex = resolve_rex_binary();
    if Command::new(&rex)
        .args(["config", "check", &init_lua_path.display().to_string()])
        .status()
        .is_ok_and(|s| s.success())
    {
        let _ = Command::new(&rex).args(["config", "reload"]).status();
    }

    println!("Installed visioner:");
    println!("  binary: {}", target_bin.display());
    println!("  legacy alias: {}", legacy_bin.display());
    println!("  rex lua: {}", visioner_lua_path.display());
    println!("  agent skill: {}", skill_dir.join("SKILL.md").display());
    println!("  examples: {}", examples_dir.display());
    Ok(())
}

pub fn uninstall_rex_stage() -> Result<()> {
    let home = env::var("HOME")
        .or_else(|_| env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());

    let rex_dir = resolve_rex_config_dir();
    for lua_name in ["visioner.lua", "stage.lua"] {
        let path = rex_dir.join(lua_name);
        if path.exists() || path.is_symlink() {
            let _ = fs::remove_file(&path);
        }
    }
    let init_lua = rex_dir.join("init.lua");
    if let Ok(existing) = fs::read_to_string(&init_lua) {
        let filtered: Vec<&str> = existing
            .lines()
            .filter(|line| {
                !line.contains("require(\"visioner\")")
                    && !line.contains("require('visioner')")
                    && !line.contains("require(\"stage\")")
                    && !line.contains("require('stage')")
            })
            .collect();
        let mut out = filtered.join("\n");
        if !out.is_empty() {
            out.push('\n');
        }
        let _ = fs::write(&init_lua, out);
    }

    for skill_name in ["visioner", "rex-stage"] {
        let skill_dir = PathBuf::from(&home)
            .join(".agents")
            .join("skills")
            .join(skill_name);
        if skill_dir.is_symlink() {
            let _ = fs::remove_file(&skill_dir);
        } else {
            let skill_file = skill_dir.join("SKILL.md");
            if skill_file.exists() {
                let _ = fs::remove_file(&skill_file);
            }
            let _ = fs::remove_dir(&skill_dir);
        }
    }

    let examples_dir = installed_examples_dir();
    let sample_src_dir = examples_dir.join("sample_src");
    for (filename, _) in BUILTIN_SAMPLE_SRC_FILES {
        let target = sample_src_dir.join(filename);
        if target.exists() {
            let _ = fs::remove_file(&target);
        }
    }
    let _ = fs::remove_dir(&sample_src_dir);
    for (filename, _) in BUILTIN_EXAMPLE_FILES {
        let target = examples_dir.join(filename);
        if target.exists() {
            let _ = fs::remove_file(&target);
        }
    }
    let _ = fs::remove_dir(&examples_dir);

    let rex = resolve_rex_binary();
    let _ = Command::new(&rex).args(["config", "reload"]).status();

    println!("Uninstalled visioner Lua plugin and agent skill.");
    Ok(())
}
