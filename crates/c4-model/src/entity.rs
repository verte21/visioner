use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum EntityPathError {
    #[error("entity path cannot be empty")]
    Empty,
    #[error("invalid entity path segment '{0}'")]
    InvalidSegment(String),
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EntityPath(String);

impl EntityPath {
    pub fn parse(raw: &str) -> Result<Self, EntityPathError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(EntityPathError::Empty);
        }
        for segment in trimmed.split('.') {
            if segment.is_empty()
                || !segment
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
            {
                return Err(EntityPathError::InvalidSegment(segment.to_string()));
            }
        }
        Ok(Self(trimmed.to_string()))
    }

    pub fn join(&self, leaf: &str) -> Result<Self, EntityPathError> {
        Self::parse(&format!("{}.{}", self.0, leaf))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn segments(&self) -> impl Iterator<Item = &str> {
        self.0.split('.')
    }

    pub fn depth(&self) -> usize {
        self.0.split('.').count()
    }

    pub fn leaf_id(&self) -> &str {
        self.0.rsplit('.').next().unwrap_or(&self.0)
    }

    pub fn parent(&self) -> Option<Self> {
        let (prefix, _) = self.0.rsplit_once('.')?;
        Some(Self(prefix.to_string()))
    }

    pub fn root_ancestor(&self) -> Self {
        let first = self.0.split('.').next().unwrap_or(&self.0);
        Self(first.to_string())
    }

    pub fn ancestors(&self) -> Vec<Self> {
        let mut result = Vec::new();
        let mut current = self.parent();
        while let Some(path) = current {
            current = path.parent();
            result.push(path);
        }
        result.reverse();
        result
    }

    pub fn is_descendant_of(&self, ancestor: &Self) -> bool {
        self.0.len() > ancestor.0.len()
            && self.0.starts_with(&ancestor.0)
            && self.0.as_bytes().get(ancestor.0.len()) == Some(&b'.')
    }

    pub fn is_same_or_descendant_of(&self, ancestor: &Self) -> bool {
        self == ancestor || self.is_descendant_of(ancestor)
    }
}

impl fmt::Display for EntityPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityLevel {
    Root,
    Container,
    Component,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Actor,
    ExternalSystem,
    SoftwareSystem,
    Service,
    WebApp,
    Mobile,
    Database,
    Cache,
    Queue,
    Worker,
    Storage,
    Component,
    State,
    Buffer,
    Concept,
}

impl EntityKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "actor" | "person" => Some(Self::Actor),
            "external" | "external_system" => Some(Self::ExternalSystem),
            "system" | "software_system" => Some(Self::SoftwareSystem),
            "service" | "api" | "container" => Some(Self::Service),
            "webapp" | "web" | "frontend" => Some(Self::WebApp),
            "mobile" | "app" => Some(Self::Mobile),
            "database" | "db" => Some(Self::Database),
            "cache" | "redis" => Some(Self::Cache),
            "queue" | "broker" | "topic" | "stream" => Some(Self::Queue),
            "worker" | "job" => Some(Self::Worker),
            "storage" | "bucket" | "blob" => Some(Self::Storage),
            "component" | "module" => Some(Self::Component),
            "state" => Some(Self::State),
            "buffer" | "slot" | "ring" | "page" => Some(Self::Buffer),
            "concept" | "node" => Some(Self::Concept),
            _ => None,
        }
    }

    pub fn badge_label(&self) -> &'static str {
        match self {
            Self::Actor => "Actor",
            Self::ExternalSystem => "External",
            Self::SoftwareSystem => "System",
            Self::Service => "Service",
            Self::WebApp => "WebApp",
            Self::Mobile => "Mobile",
            Self::Database => "Database",
            Self::Cache => "Cache",
            Self::Queue => "Queue",
            Self::Worker => "Worker",
            Self::Storage => "Storage",
            Self::Component => "Component",
            Self::State => "State",
            Self::Buffer => "Buffer",
            Self::Concept => "Concept",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccentTone {
    Blue,
    Cyan,
    Emerald,
    Amber,
    Rose,
    Violet,
    Indigo,
    Slate,
}

impl AccentTone {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "blue" => Some(Self::Blue),
            "cyan" | "teal" => Some(Self::Cyan),
            "emerald" | "green" | "ok" => Some(Self::Emerald),
            "amber" | "yellow" | "orange" | "warn" => Some(Self::Amber),
            "rose" | "red" | "coral" | "error" => Some(Self::Rose),
            "violet" | "purple" | "magenta" => Some(Self::Violet),
            "indigo" => Some(Self::Indigo),
            "slate" | "gray" | "grey" => Some(Self::Slate),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SourceLocation {
    pub path: String,
    pub start_line: u32,
    pub end_line: Option<u32>,
}

impl SourceLocation {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some((path, lines)) = trimmed.rsplit_once(':') {
            if let Some((start_s, end_s)) = lines.split_once("..") {
                let start_line = start_s.parse::<u32>().ok()?;
                let end_line = end_s.parse::<u32>().ok()?;
                return Some(Self {
                    path: path.to_string(),
                    start_line,
                    end_line: Some(end_line),
                });
            }
            if let Ok(start_line) = lines.parse::<u32>() {
                return Some(Self {
                    path: path.to_string(),
                    start_line,
                    end_line: None,
                });
            }
        }
        Some(Self {
            path: trimmed.to_string(),
            start_line: 1,
            end_line: None,
        })
    }

    pub fn display_compact(&self) -> String {
        match self.end_line {
            Some(end) => format!("{}:{}..{}", self.path, self.start_line, end),
            None => format!("{}:{}", self.path, self.start_line),
        }
    }

    pub fn short_file_display(&self) -> String {
        let base = self.path.rsplit(['/', '\\']).next().unwrap_or(&self.path);
        match self.end_line {
            Some(end) => format!("{base}:{}..{}", self.start_line, end),
            None => format!("{base}:{}", self.start_line),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspacePurpose {
    #[default]
    Architect,
    Learn,
    Build,
}

impl WorkspacePurpose {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "c4" | "architect" | "architecture" | "client" | "solution" => Some(Self::Architect),
            "learn" | "learning" | "study" | "explain" => Some(Self::Learn),
            "build" | "code" | "spec" | "implement" => Some(Self::Build),
            _ => None,
        }
    }

    pub fn slug(&self) -> &'static str {
        match self {
            Self::Architect => "c4",
            Self::Learn => "learn",
            Self::Build => "build",
        }
    }

    pub fn badge_label(&self) -> &'static str {
        match self {
            Self::Architect => "C4",
            Self::Learn => "Learn",
            Self::Build => "Build",
        }
    }

    pub fn display_title(&self) -> &'static str {
        match self {
            Self::Architect => "C4 Architect",
            Self::Learn => "Deep Learn",
            Self::Build => "Code Build",
        }
    }

    pub fn accent(&self) -> AccentTone {
        match self {
            Self::Architect => AccentTone::Blue,
            Self::Learn => AccentTone::Cyan,
            Self::Build => AccentTone::Emerald,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Architect => Self::Learn,
            Self::Learn => Self::Build,
            Self::Build => Self::Architect,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityLifecycleStatus {
    #[default]
    Existing,
    Proposed,
    Implemented,
    Risk,
}

impl EntityLifecycleStatus {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "existing" | "live" | "current" => Some(Self::Existing),
            "proposed" | "new" | "planned" | "draft" => Some(Self::Proposed),
            "implemented" | "built" | "done" => Some(Self::Implemented),
            "risk" | "deprecated" | "bottleneck" => Some(Self::Risk),
            _ => None,
        }
    }

    pub fn slug(&self) -> &'static str {
        match self {
            Self::Existing => "existing",
            Self::Proposed => "proposed",
            Self::Implemented => "implemented",
            Self::Risk => "risk",
        }
    }

    pub fn badge_label(&self) -> Option<&'static str> {
        match self {
            Self::Existing => None,
            Self::Proposed => Some("Proposed"),
            Self::Implemented => Some("Built"),
            Self::Risk => Some("Risk"),
        }
    }

    pub fn accent(&self) -> AccentTone {
        match self {
            Self::Existing => AccentTone::Blue,
            Self::Proposed => AccentTone::Emerald,
            Self::Implemented => AccentTone::Cyan,
            Self::Risk => AccentTone::Rose,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct C4Entity {
    pub path: EntityPath,
    pub label: String,
    pub description: Option<String>,
    pub level: EntityLevel,
    pub kind: EntityKind,
    pub tech: Option<String>,
    pub tags: Vec<String>,
    pub todos: Vec<String>,
    pub source: Option<SourceLocation>,
    pub initial_badge: Option<String>,
    pub accent: Option<AccentTone>,
    #[serde(default)]
    pub status: EntityLifecycleStatus,
    #[serde(default)]
    pub notes: Option<String>,
}

impl C4Entity {
    pub fn new(path: EntityPath, label: impl Into<String>, level: EntityLevel, kind: EntityKind) -> Self {
        Self {
            path,
            label: label.into(),
            description: None,
            level,
            kind,
            tech: None,
            tags: Vec::new(),
            todos: Vec::new(),
            source: None,
            initial_badge: None,
            accent: None,
            status: EntityLifecycleStatus::Existing,
            notes: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalRelationship {
    pub id: String,
    pub from: EntityPath,
    pub to: EntityPath,
    pub label: String,
    pub protocol: Option<String>,
}
