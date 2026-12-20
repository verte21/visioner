pub mod bezier_router;
pub mod sugiyama;
pub mod typography;

pub use bezier_router::{
    CubicBezierCurve, RoutedEdgeLayout, count_curve_intersections, route_edges,
};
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

    #[test]
    fn reciprocal_edges_separate_label_anchors() {
        let mut ws = C4WorkspaceModel::new("Reciprocal");
        for (id, kind) in [
            ("client", EntityKind::SoftwareSystem),
            ("auth", EntityKind::SoftwareSystem),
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
            from: EntityPath::parse("client").unwrap(),
            to: EntityPath::parse("auth").unwrap(),
            label: "Authorize".into(),
            protocol: Some("HTTPS".into()),
        });
        ws.add_relationship(CanonicalRelationship {
            id: "e2".into(),
            from: EntityPath::parse("auth").unwrap(),
            to: EntityPath::parse("client").unwrap(),
            label: "Callback".into(),
            protocol: Some("HTTPS".into()),
        });

        let metrics = EmbeddedFontMetrics::load();
        let layout = layout_scope(&ws.project_scope(None), &metrics);
        assert_eq!(layout.edges.len(), 2);
        let a = layout.edges[0].label_anchor;
        let b = layout.edges[1].label_anchor;
        let dist = ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt();
        assert!(dist > 25.0, "expected separated anchors, got dist={dist}");

        let mid_a = layout.edges[0].curve.eval_point(0.5);
        let mid_b = layout.edges[1].curve.eval_point(0.5);
        let curve_dist = ((mid_a.x - mid_b.x).powi(2) + (mid_a.y - mid_b.y).powi(2)).sqrt();
        assert!(
            curve_dist > 70.0,
            "expected reciprocal curves bowed to opposite sides (> 70px), got {curve_dist}"
        );
    }

    #[test]
    fn dense_scope_routes_edge_labels_without_overlapping_each_other_or_cards() {
        let mut ws = C4WorkspaceModel::new("Commerce");
        for (id, kind) in [
            ("gateway", EntityKind::Service),
            ("orders", EntityKind::Service),
            ("inventory", EntityKind::Service),
            ("orders_db", EntityKind::Database),
            ("kafka", EntityKind::Queue),
        ] {
            ws.upsert_entity(C4Entity::new(
                EntityPath::parse(id).unwrap(),
                id,
                EntityLevel::Root,
                kind,
            ));
        }
        for (idx, (from, to, label)) in [
            ("gateway", "orders", "CreateOrderCmd"),
            ("orders", "orders_db", "TX: order + outbox"),
            ("orders", "kafka", "OrderCreated"),
            ("kafka", "orders", "Saga reply events"),
            ("kafka", "inventory", "OrderCreated"),
            ("inventory", "kafka", "StockReserved"),
        ]
        .into_iter()
        .enumerate()
        {
            ws.add_relationship(CanonicalRelationship {
                id: format!("e{idx}"),
                from: EntityPath::parse(from).unwrap(),
                to: EntityPath::parse(to).unwrap(),
                label: label.into(),
                protocol: None,
            });
        }

        let metrics = EmbeddedFontMetrics::load();
        let layout = layout_scope(&ws.project_scope(None), &metrics);
        let label_rects: Vec<Rect> = layout
            .edges
            .iter()
            .map(|e| {
                let w = (e.label.chars().count().min(22) as f32 * 7.0 + 26.0).clamp(76.0, 220.0);
                Rect::new(e.label_anchor.x - w * 0.5, e.label_anchor.y - 14.0, w, 28.0)
            })
            .collect();
        for i in 0..label_rects.len() {
            for j in (i + 1)..label_rects.len() {
                assert!(
                    !label_rects[i].intersects(&label_rects[j]),
                    "labels {i} and {j} overlapped: {:?} vs {:?}",
                    label_rects[i],
                    label_rects[j]
                );
            }
            for node in layout.nodes.values() {
                assert!(
                    !label_rects[i].intersects(&node.rect),
                    "label {i} overlapped card {}",
                    node.path.as_str()
                );
            }
        }
    }

    #[test]
    fn cyclic_multi_system_and_container_scopes_route_with_zero_crossing_curves() {
        let metrics = EmbeddedFontMetrics::load();

        let mut saas_c1 = C4WorkspaceModel::new("SaaS C1");
        for (id, kind) in [
            ("customer", EntityKind::Actor),
            ("ops", EntityKind::Actor),
            ("stripe", EntityKind::ExternalSystem),
            ("notifier", EntityKind::ExternalSystem),
            ("commerce", EntityKind::SoftwareSystem),
            ("billing", EntityKind::SoftwareSystem),
        ] {
            saas_c1.upsert_entity(C4Entity::new(
                EntityPath::parse(id).unwrap(),
                id,
                EntityLevel::Root,
                kind,
            ));
        }
        for (idx, (from, to, label)) in [
            ("customer", "commerce", "POST /v1/orders"),
            ("ops", "billing", "Review & refund"),
            ("commerce", "billing", "StockReserved"),
            ("billing", "commerce", "PaymentDeclined"),
            ("billing", "stripe", "Capture Intent"),
            ("billing", "notifier", "Send receipt"),
        ]
        .into_iter()
        .enumerate()
        {
            saas_c1.add_relationship(CanonicalRelationship {
                id: format!("c1_{idx}"),
                from: EntityPath::parse(from).unwrap(),
                to: EntityPath::parse(to).unwrap(),
                label: label.into(),
                protocol: None,
            });
        }

        let c1_layout = layout_scope(&saas_c1.project_scope(None), &metrics);
        let billing_rank = c1_layout.nodes[&EntityPath::parse("billing").unwrap()].rank;
        let stripe_rank = c1_layout.nodes[&EntityPath::parse("stripe").unwrap()].rank;
        let notifier_rank = c1_layout.nodes[&EntityPath::parse("notifier").unwrap()].rank;
        assert!(
            stripe_rank > billing_rank,
            "expected Stripe right of Billing: stripe={stripe_rank}, billing={billing_rank}"
        );
        assert!(
            notifier_rank > billing_rank,
            "expected Notifier right of Billing: notifier={notifier_rank}, billing={billing_rank}"
        );
        assert_eq!(
            count_curve_intersections(&c1_layout.edges),
            0,
            "expected zero crossing curves in cyclic SaaS C1 scope"
        );

        let mut commerce_c2 = C4WorkspaceModel::new("Commerce C2");
        for (id, kind) in [
            ("gateway", EntityKind::Service),
            ("orders", EntityKind::Service),
            ("inventory", EntityKind::Service),
            ("orders_db", EntityKind::Database),
            ("kafka", EntityKind::Queue),
        ] {
            commerce_c2.upsert_entity(C4Entity::new(
                EntityPath::parse(id).unwrap(),
                id,
                EntityLevel::Root,
                kind,
            ));
        }
        for (idx, (from, to, label)) in [
            ("gateway", "orders", "CreateOrderCmd"),
            ("orders", "orders_db", "TX: order + outbox"),
            ("orders", "kafka", "OrderCreated"),
            ("kafka", "orders", "Saga reply events"),
            ("kafka", "inventory", "OrderCreated"),
            ("inventory", "kafka", "StockReserved"),
        ]
        .into_iter()
        .enumerate()
        {
            commerce_c2.add_relationship(CanonicalRelationship {
                id: format!("c2_{idx}"),
                from: EntityPath::parse(from).unwrap(),
                to: EntityPath::parse(to).unwrap(),
                label: label.into(),
                protocol: None,
            });
        }

        let c2_layout = layout_scope(&commerce_c2.project_scope(None), &metrics);
        assert_eq!(
            count_curve_intersections(&c2_layout.edges),
            0,
            "expected zero crossing curves in cyclic Commerce C2 scope"
        );

        let mut scoped_ws = C4WorkspaceModel::new("SaaS Scoped C2");
        for (id, level, kind) in [
            ("customer", EntityLevel::Root, EntityKind::Actor),
            ("billing", EntityLevel::Root, EntityKind::SoftwareSystem),
            ("commerce", EntityLevel::Root, EntityKind::SoftwareSystem),
            ("commerce.gateway", EntityLevel::Container, EntityKind::Service),
            ("commerce.orders", EntityLevel::Container, EntityKind::Service),
            ("commerce.inventory", EntityLevel::Container, EntityKind::Service),
            ("commerce.orders_db", EntityLevel::Container, EntityKind::Database),
            ("commerce.kafka", EntityLevel::Container, EntityKind::Queue),
        ] {
            scoped_ws.upsert_entity(C4Entity::new(
                EntityPath::parse(id).unwrap(),
                id,
                level,
                kind,
            ));
        }
        for (idx, (from, to, label)) in [
            ("customer", "commerce.gateway", "POST /v1/orders"),
            ("commerce.gateway", "commerce.orders", "CreateOrderCmd"),
            ("commerce.orders", "commerce.orders_db", "TX: order + outbox"),
            ("commerce.orders", "commerce.kafka", "OrderCreated"),
            ("commerce.kafka", "commerce.orders", "Saga reply events"),
            ("commerce.kafka", "commerce.inventory", "OrderCreated"),
            ("commerce.inventory", "commerce.kafka", "StockReserved"),
            ("commerce.kafka", "billing", "StockReserved"),
            ("billing", "commerce.kafka", "PaymentDeclined"),
        ]
        .into_iter()
        .enumerate()
        {
            scoped_ws.add_relationship(CanonicalRelationship {
                id: format!("sc2_{idx}"),
                from: EntityPath::parse(from).unwrap(),
                to: EntityPath::parse(to).unwrap(),
                label: label.into(),
                protocol: None,
            });
        }

        let commerce_path = EntityPath::parse("commerce").unwrap();
        let scoped_c2 = layout_scope(&scoped_ws.project_scope(Some(&commerce_path)), &metrics);
        assert_eq!(
            count_curve_intersections(&scoped_c2.edges),
            0,
            "expected zero crossing curves in scoped C2 commerce view with perimeter neighbors"
        );
    }

    #[test]
    fn worst_case_stress_workspace_lays_out_with_zero_card_overlaps_across_scopes() {
        let metrics = EmbeddedFontMetrics::load();
        let ws = c4_model::build_worst_case_workspace();

        let root_layout = layout_scope(&ws.project_scope(None), &metrics);
        let root_rects: Vec<Rect> = root_layout.nodes.values().map(|n| n.rect).collect();
        for i in 0..root_rects.len() {
            assert!(root_rects[i].width.is_finite() && root_rects[i].height.is_finite());
            for j in (i + 1)..root_rects.len() {
                assert!(!root_rects[i].intersects(&root_rects[j]));
            }
        }

        let c2_scope = EntityPath::parse("settlement_core_supercluster_eu_central_1").unwrap();
        let c2_layout = layout_scope(&ws.project_scope(Some(&c2_scope)), &metrics);
        let c2_rects: Vec<Rect> = c2_layout.nodes.values().map(|n| n.rect).collect();
        for i in 0..c2_rects.len() {
            assert!(c2_rects[i].width.is_finite() && c2_rects[i].height.is_finite());
            for j in (i + 1)..c2_rects.len() {
                assert!(!c2_rects[i].intersects(&c2_rects[j]));
            }
        }
    }

    #[test]
    fn runtime_flow_badge_reservation_prevents_card_height_underallocation() {
        use c4_model::{AccentTone, FlowDefinition, FlowOperation, FlowStep};

        let metrics = EmbeddedFontMetrics::load();
        let mut ws = C4WorkspaceModel::new("Fraud Risk");
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("risk").unwrap(),
            "Fraud Engine",
            EntityLevel::Root,
            EntityKind::SoftwareSystem,
        ));
        let mut scorer = C4Entity::new(
            EntityPath::parse("risk.ml_scorer").unwrap(),
            "ONNX Risk Scorer",
            EntityLevel::Component,
            EntityKind::Component,
        );
        scorer.tech = Some("Gradient Boosted Trees".to_string());
        ws.upsert_entity(scorer.clone());

        let (_, height_without_badge) =
            metrics.measure_card_dimensions_with_badge(&scorer, false, false);

        let mut step = FlowStep::new("Score");
        step.operations.push(FlowOperation::MutateNode {
            target: EntityPath::parse("risk.ml_scorer").unwrap(),
            badge: Some("0.04 ALLOW".to_string()),
            accent: Some(AccentTone::Emerald),
        });
        ws.add_flow(FlowDefinition {
            id: "score_flow".to_string(),
            title: "Score Flow".to_string(),
            steps: vec![step],
        });

        let risk_scope = EntityPath::parse("risk").unwrap();
        let layout = layout_scope(&ws.project_scope(Some(&risk_scope)), &metrics);
        let scorer_rect = layout.nodes[&EntityPath::parse("risk.ml_scorer").unwrap()].rect;
        assert!(
            scorer_rect.height >= height_without_badge + 26.0,
            "expected flow-mutated badge card height >= {}, got {}",
            height_without_badge + 26.0,
            scorer_rect.height
        );
        assert!(
            scorer_rect.height >= 128.0,
            "expected ONNX Risk Scorer card with tech + runtime badge to reserve >= 128pt, got {}",
            scorer_rect.height
        );
    }

    #[test]
    fn oauth2_c2_multi_reciprocal_hub_routes_with_zero_crossings_and_non_overlapping_labels() {
        let metrics = EmbeddedFontMetrics::load();
        let mut ws = C4WorkspaceModel::new("OAuth2 C2");
        for (id, label, level, kind) in [
            ("user", "Resource Owner (User)", EntityLevel::Root, EntityKind::Actor),
            ("attacker", "Intercepting Attacker", EntityLevel::Root, EntityKind::Actor),
            ("client_app", "Client Application", EntityLevel::Root, EntityKind::SoftwareSystem),
            ("auth_server", "Authorization Server", EntityLevel::Root, EntityKind::SoftwareSystem),
            ("auth_server.authorize_ep", "GET /authorize", EntityLevel::Container, EntityKind::Service),
            ("auth_server.grant_db", "Single-Use Code Store", EntityLevel::Container, EntityKind::Database),
            ("auth_server.token_ep", "POST /token", EntityLevel::Container, EntityKind::Service),
            ("resource_api", "Resource Server (API)", EntityLevel::Root, EntityKind::SoftwareSystem),
        ] {
            ws.upsert_entity(C4Entity::new(
                EntityPath::parse(id).unwrap(),
                label,
                level,
                kind,
            ));
        }
        for (idx, (from, to, label, proto)) in [
            ("user", "auth_server.authorize_ep", "Login & Consent", Some("HTTPS")),
            ("client_app", "auth_server.authorize_ep", "Redirect /authorize", Some("302")),
            ("auth_server.authorize_ep", "client_app", "Callback ?code", Some("302")),
            ("auth_server.authorize_ep", "auth_server.grant_db", "Store code (60s)", Some("RESP3")),
            ("client_app", "auth_server.token_ep", "POST /token (PKCE)", Some("HTTPS")),
            ("auth_server.token_ep", "client_app", "Issue JWT + RT", Some("JSON")),
            ("attacker", "auth_server.token_ep", "Replay stolen ?code", Some("HTTPS")),
            ("auth_server.token_ep", "auth_server.grant_db", "GETDEL oauth:grant", Some("RESP3")),
            ("auth_server.token_ep", "resource_api", "Publish JWKS keys", Some("HTTPS")),
        ]
        .into_iter()
        .enumerate()
        {
            ws.add_relationship(CanonicalRelationship {
                id: format!("o{idx}"),
                from: EntityPath::parse(from).unwrap(),
                to: EntityPath::parse(to).unwrap(),
                label: label.into(),
                protocol: proto.map(str::to_string),
            });
        }

        let scope = EntityPath::parse("auth_server").unwrap();
        let layout = layout_scope(&ws.project_scope(Some(&scope)), &metrics);
        assert_eq!(
            count_curve_intersections(&layout.edges),
            0,
            "expected zero crossing arrows in OAuth2 C2 multi-reciprocal hub"
        );
        let label_rects: Vec<Rect> = layout
            .edges
            .iter()
            .map(|e| {
                let w = (e.label.chars().count().min(22) as f32 * 7.0 + 26.0).clamp(76.0, 220.0);
                Rect::new(e.label_anchor.x - w * 0.5, e.label_anchor.y - 14.0, w, 28.0)
            })
            .collect();
        for i in 0..label_rects.len() {
            for j in (i + 1)..label_rects.len() {
                assert!(
                    !label_rects[i].intersects(&label_rects[j]),
                    "labels {i} ({}) and {j} ({}) overlapped: {:?} vs {:?}",
                    layout.edges[i].label,
                    layout.edges[j].label,
                    label_rects[i],
                    label_rects[j]
                );
            }
            for node in layout.nodes.values() {
                assert!(
                    !label_rects[i].intersects(&node.rect),
                    "label {i} ({}) overlapped card {}",
                    layout.edges[i].label,
                    node.path.as_str()
                );
            }
        }
    }
}
