use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::C4WorkspaceModel;
use crate::entity::{C4Entity, EntityLevel, EntityPath};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectedRelationship {
    pub from: EntityPath,
    pub to: EntityPath,
    pub primary_label: String,
    pub primary_protocol: Option<String>,
    pub aggregated_call_count: usize,
    pub canonical_edge_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectedScopeGraph {
    pub boundary: Option<EntityPath>,
    pub boundary_entity: Option<C4Entity>,
    pub internal_entities: Vec<C4Entity>,
    pub external_context_neighbors: Vec<C4Entity>,
    pub relationships: Vec<ProjectedRelationship>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ProjectedEndpoint {
    Internal(EntityPath),
    ExternalNeighbor(EntityPath),
}

impl ProjectedEndpoint {
    fn path(&self) -> &EntityPath {
        match self {
            Self::Internal(p) | Self::ExternalNeighbor(p) => p,
        }
    }

    fn is_internal(&self) -> bool {
        matches!(self, Self::Internal(_))
    }
}

pub fn project_scope(
    workspace: &C4WorkspaceModel,
    boundary: Option<&EntityPath>,
) -> ProjectedScopeGraph {
    let boundary_entity = boundary.and_then(|b| workspace.entity(b).cloned());

    let internal_entities: Vec<C4Entity> = workspace
        .entities()
        .filter(|entity| match boundary {
            None => entity.path.parent().is_none(),
            Some(b) => entity.path.parent().as_ref() == Some(b),
        })
        .cloned()
        .collect();

    let internal_set: BTreeSet<EntityPath> =
        internal_entities.iter().map(|e| e.path.clone()).collect();

    let boundary_is_container = boundary_entity
        .as_ref()
        .map(|e| e.level == EntityLevel::Container)
        .unwrap_or(false);
    let boundary_parent_system = boundary.and_then(|b| b.parent());

    let project_endpoint = |endpoint: &EntityPath| -> Option<ProjectedEndpoint> {
        for internal in &internal_set {
            if endpoint.is_same_or_descendant_of(internal) {
                return Some(ProjectedEndpoint::Internal(internal.clone()));
            }
        }
        if let Some(b) = boundary {
            if endpoint == b {
                return None;
            }
            if boundary_is_container {
                if let Some(ref parent_sys) = boundary_parent_system {
                    if endpoint.is_descendant_of(parent_sys) {
                        let mut peer = endpoint.clone();
                        while let Some(p) = peer.parent() {
                            if &p == parent_sys {
                                break;
                            }
                            peer = p;
                        }
                        if workspace.entity(&peer).is_some() && &peer != b {
                            return Some(ProjectedEndpoint::ExternalNeighbor(peer));
                        }
                    }
                }
            }
            let root = endpoint.root_ancestor();
            if workspace.entity(&root).is_some() && &root != b {
                return Some(ProjectedEndpoint::ExternalNeighbor(root));
            }
        } else {
            let root = endpoint.root_ancestor();
            if internal_set.contains(&root) {
                return Some(ProjectedEndpoint::Internal(root));
            }
        }
        None
    };

    let mut coalesced: BTreeMap<(EntityPath, EntityPath), ProjectedRelationship> = BTreeMap::new();
    let mut external_neighbor_ids: BTreeSet<EntityPath> = BTreeSet::new();
    let mut edge_order: Vec<(EntityPath, EntityPath)> = Vec::new();

    for rel in workspace.relationships() {
        let Some(src) = project_endpoint(&rel.from) else {
            continue;
        };
        let Some(dst) = project_endpoint(&rel.to) else {
            continue;
        };
        if src.path() == dst.path() {
            continue;
        }
        if !src.is_internal() && !dst.is_internal() {
            continue;
        }

        if !src.is_internal() {
            external_neighbor_ids.insert(src.path().clone());
        }
        if !dst.is_internal() {
            external_neighbor_ids.insert(dst.path().clone());
        }

        let key = (src.path().clone(), dst.path().clone());
        if let Some(existing) = coalesced.get_mut(&key) {
            existing.aggregated_call_count += 1;
            existing.canonical_edge_ids.push(rel.id.clone());
        } else {
            edge_order.push(key.clone());
            coalesced.insert(
                key,
                ProjectedRelationship {
                    from: src.path().clone(),
                    to: dst.path().clone(),
                    primary_label: rel.label.clone(),
                    primary_protocol: rel.protocol.clone(),
                    aggregated_call_count: 1,
                    canonical_edge_ids: vec![rel.id.clone()],
                },
            );
        }
    }

    let external_context_neighbors: Vec<C4Entity> = workspace
        .entities()
        .filter(|e| external_neighbor_ids.contains(&e.path))
        .cloned()
        .collect();

    let relationships: Vec<ProjectedRelationship> = edge_order
        .into_iter()
        .filter_map(|key| coalesced.remove(&key))
        .collect();

    ProjectedScopeGraph {
        boundary: boundary.cloned(),
        boundary_entity,
        internal_entities,
        external_context_neighbors,
        relationships,
    }
}
