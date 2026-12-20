use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use anyhow::Result;
use c4_model::AccentTone;
use c4_rune_view::catalog_drawer::{
    StageCatalogEntry, StageCatalogModel, StageCatalogSection, StageDeckKind,
};
use c4_rune_view::theme::StageThemeId;
use serde::{Deserialize, Serialize};

use crate::installer::{BUILTIN_EXAMPLE_FILES, installed_examples_dir, write_builtin_examples};
use crate::rex_bridge::detect_rex_session;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewerEndpointKind {
    Terminal,
    Native,
}

impl ViewerEndpointKind {
    fn socket_filename(self) -> &'static str {
        match self {
            Self::Terminal => "t.sock",
            Self::Native => "n.sock",
        }
    }

    #[cfg(not(unix))]
    fn tcp_port(self, scope: &str) -> u16 {
        let mut h = 0x811c9dc5u32;
        for &b in scope.as_bytes() {
            h ^= b as u32;
            h = h.wrapping_mul(0x01000193);
        }
        let base = 46000u16 + ((h % 3000) as u16) * 2;
        match self {
            Self::Terminal => base,
            Self::Native => base + 1,
        }
    }
}

pub struct IpcListenerGuard {
    session_scope: String,
    kind: ViewerEndpointKind,
    socket_file: Option<PathBuf>,
}

impl Drop for IpcListenerGuard {
    fn drop(&mut self) {
        if let Some(ref sock) = self.socket_file {
            let _ = fs::remove_file(sock);
        }
        let other_kind = match self.kind {
            ViewerEndpointKind::Terminal => ViewerEndpointKind::Native,
            ViewerEndpointKind::Native => ViewerEndpointKind::Terminal,
        };
        if !send_ipc_command_for_session(
            Some(&self.session_scope),
            &IpcCommand::Ping,
            Some(other_kind),
        ) {
            let _ = fs::remove_file(status_file_path_for_session(Some(&self.session_scope)));
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcCommand {
    Ping,
    LoadStage { path: String },
    Drill { path: String },
    Ascend { scope: Option<String> },
    FlowPlay,
    FlowPause,
    FlowNext,
    FlowPrev,
    FlowStep { index: usize },
    FlowSwitch { flow_id: String },
    Focus { targets: Vec<String> },
    SetTheme { theme: String },
    SetPurpose { purpose: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewerLiveStatus {
    pub stage_path: Option<String>,
    pub workspace_title: String,
    pub workspace_purpose: String,
    pub active_scope: String,
    pub selected_node: Option<String>,
    pub flow_active: bool,
    pub flow_id: Option<String>,
    pub flow_title: Option<String>,
    pub step_index: Option<usize>,
    pub total_steps: Option<usize>,
    pub step_title: Option<String>,
}

impl ViewerLiveStatus {
    pub fn from_snapshot(
        stage_path: Option<&Path>,
        snap: &c4_portal_choreography::RenderSceneSnapshot,
    ) -> Self {
        let narrative = snap.narrative.as_ref();
        Self {
            stage_path: stage_path.map(|p| p.display().to_string()),
            workspace_title: snap.workspace_title.clone(),
            workspace_purpose: snap.workspace_purpose.slug().to_string(),
            active_scope: snap
                .active_scope
                .as_ref()
                .map(|s| s.as_str().to_string())
                .unwrap_or_else(|| "root".to_string()),
            selected_node: snap.selected_node.as_ref().map(|n| n.as_str().to_string()),
            flow_active: snap.flow_active,
            flow_id: narrative.map(|n| n.flow_id.clone()),
            flow_title: narrative.map(|n| n.flow_title.clone()),
            step_index: narrative.map(|n| n.step_index + 1),
            total_steps: narrative.map(|n| n.total_steps),
            step_title: narrative.map(|n| n.step_title.clone()),
        }
    }
}

pub struct BuiltinCollectionSpec {
    pub title: &'static str,
    pub short_label: &'static str,
    pub accent: AccentTone,
    pub filenames: &'static [&'static str],
}

pub const BUILTIN_COLLECTIONS: &[BuiltinCollectionSpec] = &[
    BuiltinCollectionSpec {
        title: "OAuth 2.0 & Identity",
        short_label: "OAuth 2.0",
        accent: AccentTone::Cyan,
        filenames: &[
            "oauth2_pkce.c4stage",
            "oauth2_device_flow.c4stage",
            "oauth2_m2m_token_exchange.c4stage",
        ],
    },
    BuiltinCollectionSpec {
        title: "Commerce & Event Mesh",
        short_label: "Commerce",
        accent: AccentTone::Violet,
        filenames: &["checkout.c4stage", "saas_event_platform.c4stage"],
    },
    BuiltinCollectionSpec {
        title: "Systems, AI & Internals",
        short_label: "Internals",
        accent: AccentTone::Amber,
        filenames: &[
            "postgres_mvcc.c4stage",
            "ai_agent_rag_platform.c4stage",
            "rex_stage_architecture.c4stage",
        ],
    },
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionStageDeck {
    pub session_entries: Vec<String>,
    pub preferred_collection: Option<String>,
}

fn session_deck_file_path(session_override: Option<&str>) -> PathBuf {
    session_state_dir(session_override).join("session_stages.json")
}

fn create_private_dir_all(dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
        let root = state_root_dir();
        if root.exists() {
            let _ = fs::set_permissions(&root, fs::Permissions::from_mode(0o700));
        }
    }
    Ok(())
}

impl SessionStageDeck {
    pub fn load(session_override: Option<&str>) -> Self {
        let path = session_deck_file_path(session_override);
        let mut deck = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default();
        let mut clean = Vec::new();
        for entry in deck.session_entries {
            let p = Path::new(&entry);
            if !p.is_file() {
                continue;
            }
            let canonical = fs::canonicalize(p)
                .map(|c| c.display().to_string())
                .unwrap_or(entry);
            clean.retain(|e| e != &canonical);
            clean.push(canonical);
        }
        deck.session_entries = clean;
        deck
    }

    pub fn save(&self, session_override: Option<&str>) {
        let dir = session_state_dir(session_override);
        if create_private_dir_all(&dir).is_err() {
            return;
        }
        let path = session_deck_file_path(session_override);
        let tmp = dir.join(format!("session_stages.{}.tmp", std::process::id()));
        if let Ok(raw) = serde_json::to_string_pretty(self)
            && fs::write(&tmp, raw).is_ok()
        {
            let _ = fs::rename(&tmp, &path);
        }
    }

    pub fn record_session_stage(&mut self, abs_path: &Path) {
        let abs_str = abs_path.display().to_string();
        self.session_entries.retain(|e| e != &abs_str);
        self.session_entries.push(abs_str);
        if self.session_entries.len() > 30 {
            let excess = self.session_entries.len() - 30;
            self.session_entries.drain(0..excess);
        }
        self.preferred_collection = None;
    }
}

pub fn builtin_collection_for_filename(filename: &str) -> Option<&'static BuiltinCollectionSpec> {
    BUILTIN_COLLECTIONS
        .iter()
        .find(|spec| spec.filenames.contains(&filename))
}

fn humanize_stage_filename(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(|stem| {
            stem.split(['_', '-'])
                .filter(|part| !part.is_empty())
                .map(|part| {
                    let mut chars = part.chars();
                    match chars.next() {
                        Some(first) => {
                            let mut out = first.to_uppercase().to_string();
                            out.push_str(chars.as_str());
                            out
                        }
                        None => String::new(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Untitled Stage".to_string())
}

pub fn extract_stage_file_summary(path: &Path) -> (String, usize) {
    let fallback_title = humanize_stage_filename(path);
    let Ok(raw) = fs::read_to_string(path) else {
        return (fallback_title, 0);
    };
    let mut title = None;
    let mut flow_count = 0usize;
    for line in raw.lines() {
        let trimmed = line.trim();
        if title.is_none()
            && let Some(rest) = trimmed.strip_prefix("workspace ")
            && let Some(start) = rest.find('"')
            && let Some(end_rel) = rest[start + 1..].find('"')
        {
            let parsed = rest[start + 1..start + 1 + end_rel].trim();
            if !parsed.is_empty() {
                title = Some(parsed.to_string());
            }
        }
        if trimmed.starts_with("flow ") && trimmed.contains('{') {
            flow_count += 1;
        }
    }
    (title.unwrap_or(fallback_title), flow_count)
}

pub fn resolve_active_deck_entries(
    sections: &[StageCatalogSection],
    active_path: Option<&Path>,
    preferred_collection: Option<&str>,
) -> Option<(String, AccentTone, Vec<PathBuf>)> {
    let active_canonical =
        active_path.map(|p| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()));

    let contains_active = |section: &StageCatalogSection| -> bool {
        let Some(ref active) = active_canonical else {
            return false;
        };
        section.entries.iter().any(|e| &e.path == active)
    };

    if let Some(pref) = preferred_collection
        && let Some(section) = sections.iter().find(|s| {
            matches!(&s.deck, StageDeckKind::Collection(name) if name == pref)
                && !s.entries.is_empty()
                && (active_canonical.is_none() || contains_active(s))
        })
    {
        return Some((
            section.short_label.clone(),
            section.accent,
            section.entries.iter().map(|e| e.path.clone()).collect(),
        ));
    }

    if let Some(session_sec) = sections
        .iter()
        .find(|s| s.deck == StageDeckKind::CurrentSession && contains_active(s))
    {
        if session_sec.entries.len() >= 2 {
            return Some((
                session_sec.short_label.clone(),
                session_sec.accent,
                session_sec.entries.iter().map(|e| e.path.clone()).collect(),
            ));
        }
        if let Some(col_sec) = sections
            .iter()
            .find(|s| matches!(s.deck, StageDeckKind::Collection(_)) && contains_active(s))
            && col_sec.entries.len() >= 2
        {
            return Some((
                col_sec.short_label.clone(),
                col_sec.accent,
                col_sec.entries.iter().map(|e| e.path.clone()).collect(),
            ));
        }
        return Some((
            session_sec.short_label.clone(),
            session_sec.accent,
            session_sec.entries.iter().map(|e| e.path.clone()).collect(),
        ));
    }

    if let Some(col_sec) = sections
        .iter()
        .find(|s| matches!(s.deck, StageDeckKind::Collection(_)) && contains_active(s))
    {
        return Some((
            col_sec.short_label.clone(),
            col_sec.accent,
            col_sec.entries.iter().map(|e| e.path.clone()).collect(),
        ));
    }

    sections.iter().find(|s| !s.entries.is_empty()).map(|s| {
        (
            s.short_label.clone(),
            s.accent,
            s.entries.iter().map(|e| e.path.clone()).collect(),
        )
    })
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HistoryManifest {
    pub entries: Vec<String>,
    pub current_index: usize,
    #[serde(skip)]
    session_scope: Option<String>,
}

pub fn discover_builtin_example_paths() -> Vec<PathBuf> {
    let repo_examples_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let source_dir = if repo_examples_dir.join("checkout.c4stage").is_file() {
        repo_examples_dir
    } else {
        let _ = write_builtin_examples(false);
        installed_examples_dir()
    };
    BUILTIN_EXAMPLE_FILES
        .iter()
        .filter_map(|(filename, _)| {
            let candidate = source_dir.join(filename);
            if candidate.is_file() {
                Some(fs::canonicalize(&candidate).unwrap_or(candidate))
            } else {
                None
            }
        })
        .collect()
}

pub fn merge_and_seed_history_entries(
    global_entries: Vec<String>,
    legacy_session_entries: Vec<String>,
    builtin_paths: &[PathBuf],
    file_exists: impl Fn(&Path) -> bool,
) -> Vec<String> {
    let mut surviving: Vec<String> = Vec::new();
    for entry in global_entries
        .into_iter()
        .chain(legacy_session_entries.into_iter())
    {
        if !file_exists(Path::new(&entry)) {
            continue;
        }
        surviving.retain(|existing| existing != &entry);
        surviving.push(entry);
    }

    let existing_filenames: HashSet<OsString> = surviving
        .iter()
        .filter_map(|entry| Path::new(entry).file_name().map(OsString::from))
        .collect();

    let mut seeded: Vec<String> = Vec::new();
    for builtin in builtin_paths {
        if !file_exists(builtin) {
            continue;
        }
        let already_present = builtin
            .file_name()
            .is_some_and(|name| existing_filenames.contains(name));
        if !already_present {
            seeded.push(builtin.display().to_string());
        }
    }

    seeded.extend(surviving);
    if seeded.len() > 50 {
        let excess = seeded.len() - 50;
        seeded.drain(0..excess);
    }
    seeded
}

pub fn wrap_prev_index(current: usize, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let clamped = current.min(len - 1);
    Some(if clamped == 0 { len - 1 } else { clamped - 1 })
}

pub fn wrap_next_index(current: usize, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let clamped = current.min(len - 1);
    Some((clamped + 1) % len)
}

fn canonicalize_existing_strings(entries: Vec<String>) -> Vec<String> {
    entries
        .into_iter()
        .map(|entry| {
            fs::canonicalize(&entry)
                .map(|p| p.display().to_string())
                .unwrap_or(entry)
        })
        .collect()
}

fn write_latest_pointer_file(dir: &Path, pointer_path: &Path, desired: &str) {
    if create_private_dir_all(dir).is_err() {
        return;
    }
    let already_matches = fs::read_to_string(pointer_path)
        .map(|cur| cur == desired)
        .unwrap_or(false);
    if !already_matches {
        let tmp = dir.join(format!("latest.{}.tmp", std::process::id()));
        if fs::write(&tmp, desired).is_ok() {
            let _ = fs::rename(&tmp, pointer_path);
        }
    }
}

fn read_existing_pointer(pointer_path: &Path) -> Option<PathBuf> {
    let raw = fs::read_to_string(pointer_path).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = PathBuf::from(trimmed);
    if !candidate.is_file() {
        return None;
    }
    Some(fs::canonicalize(&candidate).unwrap_or(candidate))
}

pub fn resolve_initial_stage_path(session_scope: &str, history: &HistoryManifest) -> Option<PathBuf> {
    read_existing_pointer(&latest_pointer_path_for_session(Some(session_scope)))
        .or_else(|| read_existing_pointer(&global_latest_pointer_path()))
        .or_else(|| history.latest().filter(|p| p.is_file()))
}

impl HistoryManifest {
    pub fn load_for_session(session_override: Option<&str>) -> Self {
        let scope = resolve_session_scope(session_override);
        let global_path = global_history_file_path();
        let parsed_global = fs::read_to_string(&global_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok());
        let raw_global_entries = parsed_global
            .as_ref()
            .map(|m| m.entries.clone())
            .unwrap_or_default();
        let raw_global_index = parsed_global.as_ref().map(|m| m.current_index);

        let legacy_path = session_state_dir(Some(&scope)).join("history.json");
        let legacy_existed = legacy_path.exists();
        let legacy_entries = if legacy_existed {
            let entries = fs::read_to_string(&legacy_path)
                .ok()
                .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
                .map(|m| m.entries)
                .unwrap_or_default();
            let _ = fs::remove_file(&legacy_path);
            entries
        } else {
            Vec::new()
        };

        let builtins = discover_builtin_example_paths();
        let entries = merge_and_seed_history_entries(
            canonicalize_existing_strings(raw_global_entries.clone()),
            canonicalize_existing_strings(legacy_entries),
            &builtins,
            |p| p.is_file(),
        );
        let current_index = raw_global_index
            .unwrap_or_else(|| entries.len().saturating_sub(1))
            .min(entries.len().saturating_sub(1));

        let manifest = Self {
            entries,
            current_index,
            session_scope: Some(scope),
        };
        if legacy_existed || manifest.entries != raw_global_entries || parsed_global.is_none() {
            let _ = manifest.save();
        }
        manifest
    }

    fn reload_from_disk(&mut self) {
        let global_path = global_history_file_path();
        let disk_entries = fs::read_to_string(&global_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .map(|m| m.entries)
            .unwrap_or_default();
        let builtins = discover_builtin_example_paths();
        self.entries = merge_and_seed_history_entries(
            canonicalize_existing_strings(disk_entries),
            Vec::new(),
            &builtins,
            |p| p.is_file(),
        );
        self.current_index = self.current_index.min(self.entries.len().saturating_sub(1));
    }

    pub fn save(&self) -> Result<()> {
        let dir = state_root_dir();
        create_private_dir_all(&dir)?;
        let path = global_history_file_path();
        let tmp = dir.join(format!("history.{}.tmp", std::process::id()));
        fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn position_for_path(&mut self, active_path: Option<&Path>) -> Option<(usize, usize)> {
        if let Some(path) = active_path {
            let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            let canonical_str = canonical.display().to_string();
            if let Some(pos) = self.entries.iter().position(|e| e == &canonical_str) {
                self.current_index = pos;
            } else if let Some(target_name) = canonical.file_name()
                && let Some(pos) = self
                    .entries
                    .iter()
                    .position(|e| Path::new(e).file_name() == Some(target_name))
            {
                self.current_index = pos;
            }
        }
        self.current_index = self.current_index.min(self.entries.len().saturating_sub(1));
        if self.entries.is_empty() {
            None
        } else {
            Some((self.current_index + 1, self.entries.len()))
        }
    }

    pub fn record_latest(&mut self, stage_path: &Path) -> Result<()> {
        self.reload_from_disk();
        let abs = fs::canonicalize(stage_path).unwrap_or_else(|_| stage_path.to_path_buf());
        let abs_str = abs.display().to_string();
        self.entries.retain(|e| e != &abs_str);
        self.entries.push(abs_str);
        if self.entries.len() > 50 {
            let excess = self.entries.len() - 50;
            self.entries.drain(0..excess);
        }
        self.current_index = self.entries.len().saturating_sub(1);
        self.save()?;

        let desired = format!("{}\n", abs.display());
        let session_dir = session_state_dir(self.session_scope.as_deref());
        let session_ptr = latest_pointer_path_for_session(self.session_scope.as_deref());
        write_latest_pointer_file(&session_dir, &session_ptr, &desired);

        let root_dir = state_root_dir();
        let global_ptr = global_latest_pointer_path();
        write_latest_pointer_file(&root_dir, &global_ptr, &desired);

        let mut session_deck = SessionStageDeck::load(self.session_scope.as_deref());
        session_deck.record_session_stage(&abs);
        session_deck.save(self.session_scope.as_deref());
        Ok(())
    }

    pub fn activate_deck_choice(&mut self, stage_path: &Path, deck: &StageDeckKind) {
        let abs = fs::canonicalize(stage_path).unwrap_or_else(|_| stage_path.to_path_buf());
        let mut session_deck = SessionStageDeck::load(self.session_scope.as_deref());
        match deck {
            StageDeckKind::CurrentSession => {
                session_deck.record_session_stage(&abs);
            }
            StageDeckKind::Collection(name) => {
                session_deck.preferred_collection = Some(name.clone());
            }
            StageDeckKind::Recent => {
                session_deck.preferred_collection = None;
            }
        }
        session_deck.save(self.session_scope.as_deref());
    }

    pub fn build_catalog_model(&mut self, active_path: Option<&Path>) -> StageCatalogModel {
        self.reload_from_disk();
        let active_canonical =
            active_path.map(|p| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()));
        let session_deck = SessionStageDeck::load(self.session_scope.as_deref());
        let builtins = discover_builtin_example_paths();

        let make_entry = |path: &Path, badge: Option<String>| -> StageCatalogEntry {
            let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            let (title, flow_count) = extract_stage_file_summary(&canonical);
            let file_name = canonical
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("stage.c4stage")
                .to_string();
            let is_active = active_canonical.as_ref() == Some(&canonical);
            StageCatalogEntry {
                path: canonical,
                title,
                file_name,
                flow_count,
                is_active,
                badge,
            }
        };

        let mut sections: Vec<StageCatalogSection> = Vec::new();
        let mut seen_in_session: HashSet<PathBuf> = HashSet::new();
        let mut session_entries: Vec<StageCatalogEntry> = Vec::new();
        for raw in session_deck.session_entries.iter().rev() {
            let p = Path::new(raw);
            if !p.is_file() {
                continue;
            }
            let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let badge = builtin_collection_for_filename(fname).map(|c| c.short_label.to_string());
            let entry = make_entry(p, badge);
            seen_in_session.insert(entry.path.clone());
            session_entries.push(entry);
        }
        sections.push(StageCatalogSection {
            deck: StageDeckKind::CurrentSession,
            title: "Current Session".to_string(),
            short_label: "Session".to_string(),
            accent: AccentTone::Emerald,
            is_builtin_library: false,
            entries: session_entries,
        });

        let builtin_dirs: HashSet<PathBuf> = builtins
            .iter()
            .filter_map(|p| p.parent().map(Path::to_path_buf))
            .collect();
        if let Some(ref active) = active_canonical
            && let Some(parent) = active.parent()
            && !builtin_dirs.contains(parent)
            && !parent.starts_with("/tmp")
            && !parent.starts_with("/private/tmp")
        {
            let mut siblings: Vec<PathBuf> = fs::read_dir(parent)
                .ok()
                .into_iter()
                .flatten()
                .filter_map(|res| res.ok().map(|e| e.path()))
                .filter(|p| {
                    p.is_file()
                        && p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|ext| {
                                ext.eq_ignore_ascii_case("c4stage")
                                    || ext.eq_ignore_ascii_case("vision")
                            })
                })
                .collect();
            siblings.sort();
            if siblings.len() >= 2 {
                let dir_name = parent
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Project")
                    .to_string();
                let title = format!("Project: {dir_name}");
                let entries = siblings
                    .iter()
                    .map(|p| make_entry(p, None))
                    .collect();
                sections.push(StageCatalogSection {
                    deck: StageDeckKind::Collection(title.clone()),
                    title,
                    short_label: dir_name,
                    accent: AccentTone::Blue,
                    is_builtin_library: false,
                    entries,
                });
            }
        }

        let mut seen_builtins: HashSet<PathBuf> = HashSet::new();
        for spec in BUILTIN_COLLECTIONS {
            let mut col_entries = Vec::new();
            for &fname in spec.filenames {
                if let Some(found) = builtins
                    .iter()
                    .find(|p| p.file_name().and_then(|n| n.to_str()) == Some(fname))
                {
                    let entry = make_entry(found, None);
                    seen_builtins.insert(entry.path.clone());
                    col_entries.push(entry);
                }
            }
            if !col_entries.is_empty() {
                sections.push(StageCatalogSection {
                    deck: StageDeckKind::Collection(spec.title.to_string()),
                    title: spec.title.to_string(),
                    short_label: spec.short_label.to_string(),
                    accent: spec.accent,
                    is_builtin_library: true,
                    entries: col_entries,
                });
            }
        }

        let mut recent_entries = Vec::new();
        for raw in self.entries.iter().rev() {
            let p = Path::new(raw);
            if !p.is_file() {
                continue;
            }
            let canonical = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
            if seen_in_session.contains(&canonical) || seen_builtins.contains(&canonical) {
                continue;
            }
            recent_entries.push(make_entry(&canonical, None));
        }
        if !recent_entries.is_empty() {
            sections.push(StageCatalogSection {
                deck: StageDeckKind::Recent,
                title: "Recent (Other Sessions)".to_string(),
                short_label: "Recent".to_string(),
                accent: AccentTone::Blue,
                is_builtin_library: false,
                entries: recent_entries,
            });
        }

        let (active_deck_badge, active_deck_accent) = match resolve_active_deck_entries(
            &sections,
            active_canonical.as_deref(),
            session_deck.preferred_collection.as_deref(),
        ) {
            Some((short_label, accent, deck_paths)) => {
                let pos = active_canonical
                    .as_ref()
                    .and_then(|cur| deck_paths.iter().position(|p| p == cur))
                    .map(|i| i + 1)
                    .unwrap_or(1);
                let total = deck_paths.len().max(1);
                (Some(format!("{short_label} {pos}/{total}")), Some(accent))
            }
            None => (None, None),
        };

        StageCatalogModel {
            active_deck_badge,
            active_deck_accent,
            sections,
        }
    }

    pub fn step_active_deck(&mut self, active_path: Option<&Path>, forward: bool) -> Option<PathBuf> {
        let catalog = self.build_catalog_model(active_path);
        let session_deck = SessionStageDeck::load(self.session_scope.as_deref());
        let active_canonical =
            active_path.map(|p| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()));

        if let Some((_, _, deck_paths)) = resolve_active_deck_entries(
            &catalog.sections,
            active_canonical.as_deref(),
            session_deck.preferred_collection.as_deref(),
        ) && deck_paths.len() > 1
        {
            let cur_idx = active_canonical
                .as_ref()
                .and_then(|cur| deck_paths.iter().position(|p| p == cur))
                .unwrap_or(0);
            let next_idx = if forward {
                wrap_next_index(cur_idx, deck_paths.len())?
            } else {
                wrap_prev_index(cur_idx, deck_paths.len())?
            };
            return deck_paths.get(next_idx).cloned();
        }

        if forward {
            self.step_next(active_path)
        } else {
            self.step_prev(active_path)
        }
    }

    pub fn latest(&self) -> Option<PathBuf> {
        self.entries.last().map(PathBuf::from)
    }

    pub fn step_prev(&mut self, active_path: Option<&Path>) -> Option<PathBuf> {
        self.reload_from_disk();
        let _ = self.position_for_path(active_path);
        let next_idx = wrap_prev_index(self.current_index, self.entries.len())?;
        self.current_index = next_idx;
        let _ = self.save();
        self.entries.get(self.current_index).map(PathBuf::from)
    }

    pub fn step_next(&mut self, active_path: Option<&Path>) -> Option<PathBuf> {
        self.reload_from_disk();
        let _ = self.position_for_path(active_path);
        let next_idx = wrap_next_index(self.current_index, self.entries.len())?;
        self.current_index = next_idx;
        let _ = self.save();
        self.entries.get(self.current_index).map(PathBuf::from)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StagePreferences {
    pub theme: String,
}

fn preferences_file_path() -> PathBuf {
    state_root_dir().join("preferences.json")
}

fn legacy_preferences_file_path() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_STATE_HOME")
        && !xdg.trim().is_empty()
    {
        return PathBuf::from(xdg).join("rex-stage").join("preferences.json");
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(home)
        .join(".local")
        .join("state")
        .join("rex-stage")
        .join("preferences.json")
}

pub fn load_preferred_theme() -> StageThemeId {
    let raw = fs::read_to_string(preferences_file_path())
        .or_else(|_| fs::read_to_string(legacy_preferences_file_path()));
    raw.ok()
        .and_then(|raw| serde_json::from_str::<StagePreferences>(&raw).ok())
        .and_then(|prefs| StageThemeId::parse(&prefs.theme))
        .unwrap_or_default()
}

pub fn save_preferred_theme(theme: StageThemeId) {
    let dir = state_root_dir();
    if create_private_dir_all(&dir).is_err() {
        return;
    }
    let path = preferences_file_path();
    let tmp = dir.join(format!("preferences.{}.tmp", std::process::id()));
    let prefs = StagePreferences {
        theme: theme.slug().to_string(),
    };
    if let Ok(raw) = serde_json::to_string_pretty(&prefs)
        && fs::write(&tmp, raw).is_ok()
    {
        let _ = fs::rename(&tmp, &path);
    }
}

pub fn state_root_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_STATE_HOME")
        && !xdg.trim().is_empty()
    {
        return PathBuf::from(xdg).join("visioner");
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(home)
        .join(".local")
        .join("state")
        .join("visioner")
}

pub fn resolve_session_scope(explicit: Option<&str>) -> String {
    let raw = explicit
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            std::env::var("REX_SESSION")
                .ok()
                .filter(|s| !s.trim().is_empty())
        })
        .or_else(|| detect_rex_session().map(|c| c.session_id))
        .unwrap_or_else(|| "default".to_string());

    let stripped = raw.strip_prefix("session:").unwrap_or(&raw);
    let clean: String = stripped
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(24)
        .collect();
    if clean.is_empty() {
        "default".to_string()
    } else {
        clean
    }
}

pub fn session_state_dir(session_override: Option<&str>) -> PathBuf {
    let scope = resolve_session_scope(session_override);
    state_root_dir().join("s").join(scope)
}

pub fn socket_path_for_session(session_override: Option<&str>, kind: ViewerEndpointKind) -> PathBuf {
    session_state_dir(session_override).join(kind.socket_filename())
}

pub fn global_history_file_path() -> PathBuf {
    state_root_dir().join("history.json")
}

pub fn global_latest_pointer_path() -> PathBuf {
    state_root_dir().join("latest.path")
}

pub fn latest_pointer_path_for_session(session_override: Option<&str>) -> PathBuf {
    session_state_dir(session_override).join("latest.path")
}

pub fn status_file_path_for_session(session_override: Option<&str>) -> PathBuf {
    session_state_dir(session_override).join("status.json")
}

pub fn write_viewer_status_for_session(session_override: Option<&str>, status: &ViewerLiveStatus) {
    let dir = session_state_dir(session_override);
    if create_private_dir_all(&dir).is_err() {
        return;
    }
    let path = status_file_path_for_session(session_override);
    let tmp = dir.join(format!("status.{}.tmp", std::process::id()));
    if let Ok(json) = serde_json::to_string_pretty(status)
        && fs::write(&tmp, json).is_ok()
    {
        let _ = fs::rename(&tmp, &path);
    }
}

pub fn read_viewer_status(session_override: Option<&str>) -> Option<ViewerLiveStatus> {
    if !send_ipc_command_for_session(session_override, &IpcCommand::Ping, None) {
        let _ = fs::remove_file(status_file_path_for_session(session_override));
        return None;
    }
    let raw = fs::read_to_string(status_file_path_for_session(session_override)).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn send_ipc_command(cmd: &IpcCommand) -> bool {
    send_ipc_command_for_session(None, cmd, None)
}

#[cfg(unix)]
pub fn send_ipc_command_for_session(
    session_override: Option<&str>,
    cmd: &IpcCommand,
    target_kind: Option<ViewerEndpointKind>,
) -> bool {
    use std::os::unix::net::UnixStream;
    let Ok(line) = serde_json::to_string(cmd) else {
        return false;
    };
    let targets: &[ViewerEndpointKind] = match target_kind {
        Some(ViewerEndpointKind::Terminal) => &[ViewerEndpointKind::Terminal],
        Some(ViewerEndpointKind::Native) => &[ViewerEndpointKind::Native],
        None => &[ViewerEndpointKind::Terminal, ViewerEndpointKind::Native],
    };
    let mut delivered = false;
    for &kind in targets {
        let sock = socket_path_for_session(session_override, kind);
        if !sock.exists() {
            continue;
        }
        match UnixStream::connect(&sock) {
            Ok(mut stream) => {
                let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
                if stream.write_all(line.as_bytes()).is_ok()
                    && stream.write_all(b"\n").is_ok()
                    && stream.flush().is_ok()
                {
                    delivered = true;
                }
            }
            Err(_) => {
                let _ = fs::remove_file(&sock);
            }
        }
    }
    delivered
}

#[cfg(not(unix))]
pub fn send_ipc_command_for_session(
    session_override: Option<&str>,
    cmd: &IpcCommand,
    target_kind: Option<ViewerEndpointKind>,
) -> bool {
    use std::net::{SocketAddr, TcpStream};
    let Ok(line) = serde_json::to_string(cmd) else {
        return false;
    };
    let scope = resolve_session_scope(session_override);
    let targets: &[ViewerEndpointKind] = match target_kind {
        Some(ViewerEndpointKind::Terminal) => &[ViewerEndpointKind::Terminal],
        Some(ViewerEndpointKind::Native) => &[ViewerEndpointKind::Native],
        None => &[ViewerEndpointKind::Terminal, ViewerEndpointKind::Native],
    };
    let mut delivered = false;
    for &kind in targets {
        let addr = SocketAddr::from(([127, 0, 0, 1], kind.tcp_port(&scope)));
        if let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(120)) {
            let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
            if stream.write_all(line.as_bytes()).is_ok()
                && stream.write_all(b"\n").is_ok()
                && stream.flush().is_ok()
            {
                delivered = true;
            }
        }
    }
    delivered
}

#[cfg(unix)]
pub fn start_ipc_listener_with_wake(
    session_override: Option<&str>,
    kind: ViewerEndpointKind,
    on_wake: impl Fn() + Send + 'static,
) -> Result<(Receiver<IpcCommand>, IpcListenerGuard)> {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;
    let scope = resolve_session_scope(session_override);
    let dir = session_state_dir(Some(&scope));
    create_private_dir_all(&dir)?;
    let sock = socket_path_for_session(Some(&scope), kind);
    if sock.exists() {
        let _ = fs::remove_file(&sock);
    }
    let listener = UnixListener::bind(&sock)?;
    let _ = fs::set_permissions(&sock, fs::Permissions::from_mode(0o600));
    let (tx, rx): (Sender<IpcCommand>, Receiver<IpcCommand>) = mpsc::channel();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
            let reader = BufReader::new(stream.take(65_536));
            for line in reader.lines().map_while(Result::ok) {
                if let Ok(cmd) = serde_json::from_str::<IpcCommand>(&line) {
                    if tx.send(cmd).is_err() {
                        return;
                    }
                    on_wake();
                }
            }
        }
    });
    Ok((
        rx,
        IpcListenerGuard {
            session_scope: scope,
            kind,
            socket_file: Some(sock),
        },
    ))
}

#[cfg(not(unix))]
pub fn start_ipc_listener_with_wake(
    session_override: Option<&str>,
    kind: ViewerEndpointKind,
    on_wake: impl Fn() + Send + 'static,
) -> Result<(Receiver<IpcCommand>, IpcListenerGuard)> {
    use std::net::TcpListener;
    let scope = resolve_session_scope(session_override);
    let dir = session_state_dir(Some(&scope));
    fs::create_dir_all(&dir)?;
    let listener = TcpListener::bind(("127.0.0.1", kind.tcp_port(&scope)))?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
            let reader = BufReader::new(stream.take(65_536));
            for line in reader.lines().map_while(Result::ok) {
                if let Ok(cmd) = serde_json::from_str::<IpcCommand>(&line) {
                    if tx.send(cmd).is_err() {
                        return;
                    }
                    on_wake();
                }
            }
        }
    });
    Ok((
        rx,
        IpcListenerGuard {
            session_scope: scope,
            kind,
            socket_file: None,
        },
    ))
}
