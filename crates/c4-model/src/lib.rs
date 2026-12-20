pub mod entity;
pub mod flow;
pub mod projection;
pub mod stress_fixture;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

pub use entity::{
    AccentTone, C4Entity, CanonicalRelationship, EntityKind, EntityLevel, EntityLifecycleStatus,
    EntityPath, EntityPathError, SourceLocation, WorkspacePurpose,
};
pub use flow::{FlowDefinition, FlowOperation, FlowStep, InspectGroup};
pub use projection::{ProjectedRelationship, ProjectedScopeGraph, project_scope};
pub use stress_fixture::build_worst_case_workspace;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeQueryResult {
    pub workspace_title: String,
    pub scope: Option<EntityPath>,
    pub depth: usize,
    pub entities: Vec<C4Entity>,
    pub projected: ProjectedScopeGraph,
    pub flows: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct C4WorkspaceModel {
    pub title: String,
    #[serde(default)]
    pub purpose: WorkspacePurpose,
    #[serde(default)]
    pub notes: Option<String>,
    entities: BTreeMap<EntityPath, C4Entity>,
    entity_order: Vec<EntityPath>,
    relationships: Vec<CanonicalRelationship>,
    flows: Vec<FlowDefinition>,
}

impl C4WorkspaceModel {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            purpose: WorkspacePurpose::Architect,
            notes: None,
            entities: BTreeMap::new(),
            entity_order: Vec::new(),
            relationships: Vec::new(),
            flows: Vec::new(),
        }
    }

    pub fn upsert_entity(&mut self, entity: C4Entity) {
        let path = entity.path.clone();
        if !self.entities.contains_key(&path) {
            self.entity_order.push(path.clone());
        }
        self.entities.insert(path, entity);
    }

    pub fn merge_extension(&mut self, children: Vec<C4Entity>) {
        for child in children {
            if let Some(existing) = self.entities.get_mut(&child.path) {
                if !child.label.is_empty() {
                    existing.label = child.label;
                }
                if child.description.is_some() {
                    existing.description = child.description;
                }
                if child.tech.is_some() {
                    existing.tech = child.tech;
                }
                if child.source.is_some() {
                    existing.source = child.source;
                }
                if child.initial_badge.is_some() {
                    existing.initial_badge = child.initial_badge;
                }
                if child.accent.is_some() {
                    existing.accent = child.accent;
                }
                if child.status != EntityLifecycleStatus::Existing {
                    existing.status = child.status;
                }
                if child.notes.is_some() {
                    existing.notes = child.notes;
                }
                for tag in child.tags {
                    if !existing.tags.contains(&tag) {
                        existing.tags.push(tag);
                    }
                }
                for todo in child.todos {
                    if !existing.todos.contains(&todo) {
                        existing.todos.push(todo);
                    }
                }
            } else {
                self.upsert_entity(child);
            }
        }
    }

    pub fn add_relationship(&mut self, relationship: CanonicalRelationship) {
        self.relationships.push(relationship);
    }

    pub fn add_flow(&mut self, flow: FlowDefinition) {
        if let Some(existing) = self.flows.iter_mut().find(|f| f.id == flow.id) {
            *existing = flow;
        } else {
            self.flows.push(flow);
        }
    }

    pub fn entity(&self, path: &EntityPath) -> Option<&C4Entity> {
        self.entities.get(path)
    }

    pub fn entity_mut(&mut self, path: &EntityPath) -> Option<&mut C4Entity> {
        self.entities.get_mut(path)
    }

    pub fn entities(&self) -> impl Iterator<Item = &C4Entity> {
        self.entity_order.iter().filter_map(|p| self.entities.get(p))
    }

    pub fn all_paths(&self) -> Vec<EntityPath> {
        self.entity_order.clone()
    }

    pub fn children_of(&self, parent: Option<&EntityPath>) -> Vec<&C4Entity> {
        self.entities()
            .filter(|e| e.path.parent().as_ref() == parent)
            .collect()
    }

    pub fn has_children(&self, path: &EntityPath) -> bool {
        self.entities()
            .any(|e| e.path.parent().as_ref() == Some(path))
    }

    pub fn child_count(&self, path: &EntityPath) -> usize {
        self.entities()
            .filter(|e| e.path.parent().as_ref() == Some(path))
            .count()
    }

    pub fn relationships(&self) -> &[CanonicalRelationship] {
        &self.relationships
    }

    pub fn flows(&self) -> &[FlowDefinition] {
        &self.flows
    }

    pub fn flow(&self, id: &str) -> Option<&FlowDefinition> {
        self.flows.iter().find(|f| f.id == id)
    }

    pub fn runtime_badge_entities(&self) -> BTreeSet<EntityPath> {
        let mut set = BTreeSet::new();
        for entity in self.entities.values() {
            if entity.initial_badge.is_some() {
                set.insert(entity.path.clone());
            }
        }
        for flow in &self.flows {
            for step in &flow.steps {
                for op in &step.operations {
                    if let FlowOperation::MutateNode {
                        target,
                        badge: Some(_),
                        ..
                    } = op
                    {
                        set.insert(target.clone());
                    }
                }
            }
        }
        set
    }

    pub fn project_scope(&self, boundary: Option<&EntityPath>) -> ProjectedScopeGraph {
        project_scope(self, boundary)
    }

    pub fn query_scope(&self, scope: Option<&EntityPath>, depth: usize) -> ScopeQueryResult {
        let base_depth = scope.map(|s| s.depth()).unwrap_or(0);
        let max_depth = base_depth + depth.max(1);
        let entities = self
            .entities()
            .filter(|entity| {
                let within_scope = match scope {
                    None => true,
                    Some(s) => entity.path.is_same_or_descendant_of(s),
                };
                within_scope && entity.path.depth() <= max_depth
            })
            .cloned()
            .collect();

        ScopeQueryResult {
            workspace_title: self.title.clone(),
            scope: scope.cloned(),
            depth,
            entities,
            projected: self.project_scope(scope),
            flows: self.flows.iter().map(|f| f.id.clone()).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_checkout_workspace() -> C4WorkspaceModel {
        let mut ws = C4WorkspaceModel::new("Checkout Platform");
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("customer").unwrap(),
            "Customer",
            EntityLevel::Root,
            EntityKind::Actor,
        ));
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("stripe").unwrap(),
            "Stripe API",
            EntityLevel::Root,
            EntityKind::ExternalSystem,
        ));
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("payments").unwrap(),
            "Payments Platform",
            EntityLevel::Root,
            EntityKind::SoftwareSystem,
        ));
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("payments.api").unwrap(),
            "Checkout API",
            EntityLevel::Container,
            EntityKind::Service,
        ));
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("payments.api.auth_mw").unwrap(),
            "Auth & Idempotency",
            EntityLevel::Component,
            EntityKind::Component,
        ));
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("payments.api.orchestrator").unwrap(),
            "Charge Orchestrator",
            EntityLevel::Component,
            EntityKind::Component,
        ));
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("payments.risk").unwrap(),
            "Fraud Engine",
            EntityLevel::Container,
            EntityKind::Service,
        ));
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("payments.ledger_db").unwrap(),
            "Ledger DB",
            EntityLevel::Container,
            EntityKind::Database,
        ));

        ws.merge_extension(vec![
            C4Entity::new(
                EntityPath::parse("payments.risk.velocity").unwrap(),
                "Velocity Rules",
                EntityLevel::Component,
                EntityKind::Component,
            ),
            C4Entity::new(
                EntityPath::parse("payments.risk.ml_scorer").unwrap(),
                "ONNX Risk Scorer",
                EntityLevel::Component,
                EntityKind::Component,
            ),
        ]);

        let edges = [
            ("e1", "customer", "payments.api.auth_mw", "POST /v1/charges", Some("HTTPS")),
            ("e2", "payments.api.auth_mw", "payments.api.orchestrator", "ValidatedChargeCmd", None),
            ("e3", "payments.api.orchestrator", "payments.risk.velocity", "ScoreRiskReq", Some("gRPC")),
            ("e4", "payments.risk.velocity", "payments.risk.ml_scorer", "FeatureVector", None),
            ("e5", "payments.api.orchestrator", "payments.ledger_db", "Append journal entries", Some("SQL Tx")),
            ("e6", "payments.api.orchestrator", "stripe", "Capture PaymentIntent", Some("HTTPS")),
        ];
        for (id, from, to, label, proto) in edges {
            ws.add_relationship(CanonicalRelationship {
                id: id.to_string(),
                from: EntityPath::parse(from).unwrap(),
                to: EntityPath::parse(to).unwrap(),
                label: label.to_string(),
                protocol: proto.map(str::to_string),
            });
        }
        ws
    }

    #[test]
    fn c1_projection_rolls_up_deep_edges_without_self_loops() {
        let ws = sample_checkout_workspace();
        let c1 = ws.project_scope(None);
        assert_eq!(c1.internal_entities.len(), 3);
        assert!(c1.external_context_neighbors.is_empty());
        assert_eq!(c1.relationships.len(), 2);
        assert_eq!(c1.relationships[0].from.as_str(), "customer");
        assert_eq!(c1.relationships[0].to.as_str(), "payments");
        assert_eq!(c1.relationships[1].from.as_str(), "payments");
        assert_eq!(c1.relationships[1].to.as_str(), "stripe");
    }

    #[test]
    fn c2_projection_pins_connected_external_context_neighbors() {
        let ws = sample_checkout_workspace();
        let payments = EntityPath::parse("payments").unwrap();
        let c2 = ws.project_scope(Some(&payments));
        assert_eq!(c2.internal_entities.len(), 3);
        let neighbor_ids: Vec<&str> = c2
            .external_context_neighbors
            .iter()
            .map(|e| e.path.as_str())
            .collect();
        assert_eq!(neighbor_ids, vec!["customer", "stripe"]);
        assert_eq!(c2.relationships.len(), 4);
    }

    #[test]
    fn c3_projection_lifts_sibling_container_as_peer_context_neighbor() {
        let ws = sample_checkout_workspace();
        let risk = EntityPath::parse("payments.risk").unwrap();
        let c3 = ws.project_scope(Some(&risk));
        assert_eq!(c3.internal_entities.len(), 2);
        let neighbor_ids: Vec<&str> = c3
            .external_context_neighbors
            .iter()
            .map(|e| e.path.as_str())
            .collect();
        assert_eq!(neighbor_ids, vec!["payments.api"]);
        assert_eq!(c3.relationships.len(), 2);
    }

    #[test]
    fn runtime_badge_entities_collects_static_and_flow_mutated_badges() {
        let mut ws = sample_checkout_workspace();
        ws.entity_mut(&EntityPath::parse("stripe").unwrap())
            .unwrap()
            .initial_badge = Some("READY".to_string());
        let mut step = FlowStep::new("Score");
        step.operations.push(FlowOperation::MutateNode {
            target: EntityPath::parse("payments.risk.ml_scorer").unwrap(),
            badge: Some("0.04 ALLOW".to_string()),
            accent: Some(AccentTone::Emerald),
        });
        ws.add_flow(FlowDefinition {
            id: "f1".to_string(),
            title: "Flow".to_string(),
            steps: vec![step],
        });

        let badges = ws.runtime_badge_entities();
        assert!(badges.contains(&EntityPath::parse("stripe").unwrap()));
        assert!(badges.contains(&EntityPath::parse("payments.risk.ml_scorer").unwrap()));
        assert!(!badges.contains(&EntityPath::parse("customer").unwrap()));
    }

    #[test]
    fn c4_projection_rejects_undeclared_descendants_and_enclosing_ancestors() {
        let mut ws = sample_checkout_workspace();
        ws.add_relationship(CanonicalRelationship {
            id: "ghost_internal".to_string(),
            from: EntityPath::parse("payments.risk.velocity").unwrap(),
            to: EntityPath::parse("payments.risk.undeclared_ghost").unwrap(),
            label: "Ghost".to_string(),
            protocol: None,
        });
        ws.add_relationship(CanonicalRelationship {
            id: "ancestor_self".to_string(),
            from: EntityPath::parse("payments.risk.velocity").unwrap(),
            to: EntityPath::parse("payments").unwrap(),
            label: "Parent".to_string(),
            protocol: None,
        });

        let risk = EntityPath::parse("payments.risk").unwrap();
        let projected = ws.project_scope(Some(&risk));
        assert!(
            projected
                .external_context_neighbors
                .iter()
                .all(|n| n.path.as_str() != "payments"),
            "enclosing parent system must never project as an external neighbor of its own container"
        );
    }
}
