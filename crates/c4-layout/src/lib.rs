pub mod bezier_router;
pub mod sugiyama;
pub mod typography;

pub use bezier_router::{CubicBezierCurve, RoutedEdgeLayout, route_edges};
pub use sugiyama::{BoundaryFrameLayout, NodeCardLayout, Point, Rect, ScopeLayout, layout_scope};
pub use typography::{EmbeddedFontMetrics, FIRA_CODE_REGULAR, ROBOTO_BOLD, ROBOTO_REGULAR};

#[cfg(test)]
mod tests {
    use c4_model::{
        C4Entity, C4WorkspaceModel, CanonicalRelationship, EntityKind, EntityLevel, EntityPath,
    };

    use super::*;

    #[test]
    fn settled_layout_has_no_overlapping_node_boxes() {
        let mut ws = C4WorkspaceModel::new("Test");
        for (id, kind) in [
            ("customer", EntityKind::Actor),
            ("payments", EntityKind::SoftwareSystem),
            ("stripe", EntityKind::ExternalSystem),
        ] {
            ws.upsert_entity(C4Entity::new(
                EntityPath::parse(id).unwrap(),
                id,
                EntityLevel::Root,
                kind,
            ));
        }
        ws.add_relationship(CanonicalRelationship {
            id: "e1".into(),
            from: EntityPath::parse("customer").unwrap(),
            to: EntityPath::parse("payments").unwrap(),
            label: "Charge".into(),
            protocol: Some("HTTPS".into()),
        });
        ws.add_relationship(CanonicalRelationship {
            id: "e2".into(),
            from: EntityPath::parse("payments").unwrap(),
            to: EntityPath::parse("stripe").unwrap(),
            label: "Capture".into(),
            protocol: Some("HTTPS".into()),
        });

        let metrics = EmbeddedFontMetrics::load();
        let layout = layout_scope(&ws.project_scope(None), &metrics);
        let rects: Vec<Rect> = layout.nodes.values().map(|n| n.rect).collect();
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                assert!(!rects[i].intersects(&rects[j]));
            }
        }
        assert_eq!(layout.edges.len(), 2);
    }
}
