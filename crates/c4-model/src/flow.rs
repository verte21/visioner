use serde::{Deserialize, Serialize};

use crate::entity::{AccentTone, EntityPath, SourceLocation};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectGroup {
    pub title: String,
    pub entries: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum FlowOperation {
    SetLevel {
        scope: Option<EntityPath>,
    },
    Focus {
        targets: Vec<EntityPath>,
    },
    DrillInto {
        target: EntityPath,
    },
    AscendTo {
        scope: Option<EntityPath>,
    },
    SendPacket {
        from: EntityPath,
        to: EntityPath,
        payload: String,
        parallel_group: Option<u32>,
    },
    MutateNode {
        target: EntityPath,
        badge: Option<String>,
        accent: Option<AccentTone>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowStep {
    pub title: String,
    pub explain: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub source: Option<SourceLocation>,
    pub inspect_groups: Vec<InspectGroup>,
    pub operations: Vec<FlowOperation>,
}

impl FlowStep {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            explain: None,
            notes: None,
            source: None,
            inspect_groups: Vec::new(),
            operations: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowDefinition {
    pub id: String,
    pub title: String,
    pub steps: Vec<FlowStep>,
}
