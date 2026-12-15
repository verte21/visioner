pub mod camera;
pub mod flow_director;
pub mod portal;

pub use camera::{CameraPose, SpringCamera};
pub use flow_director::{
    ActivePacketPose, BoundaryVisualPose, BreadcrumbSegment, DirectorCommand, EdgeVisualPose,
    NodeVisualPose, RenderSceneSnapshot, StageDirector, StepNarrative,
};
pub use portal::{PortalTransition, PortalTransitionPhase};

#[cfg(test)]
mod tests {
    use c4_model::{
        C4Entity, C4WorkspaceModel, CanonicalRelationship, EntityKind, EntityLevel, EntityPath,
        FlowDefinition, FlowOperation, FlowStep,
    };

    use super::*;

    fn checkout_workspace() -> C4WorkspaceModel {
        let mut ws = C4WorkspaceModel::new("Checkout");
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("customer").unwrap(),
            "Customer",
            EntityLevel::Root,
            EntityKind::Actor,
        ));
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("payments").unwrap(),
            "Payments",
            EntityLevel::Root,
            EntityKind::SoftwareSystem,
        ));
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("payments.api").unwrap(),
            "API",
            EntityLevel::Container,
            EntityKind::Service,
        ));
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("payments.risk").unwrap(),
            "Risk",
            EntityLevel::Container,
            EntityKind::Service,
        ));
        ws.upsert_entity(C4Entity::new(
            EntityPath::parse("payments.risk.scorer").unwrap(),
            "Scorer",
            EntityLevel::Component,
            EntityKind::Component,
        ));
        ws.add_relationship(CanonicalRelationship {
            id: "e1".into(),
            from: EntityPath::parse("customer").unwrap(),
            to: EntityPath::parse("payments.api").unwrap(),
            label: "POST".into(),
            protocol: Some("HTTPS".into()),
        });
        ws.add_relationship(CanonicalRelationship {
            id: "e2".into(),
            from: EntityPath::parse("payments.api").unwrap(),
            to: EntityPath::parse("payments.risk.scorer").unwrap(),
            label: "Score".into(),
            protocol: Some("gRPC".into()),
        });
        let mut step1 = FlowStep::new("Dive to payments");
        step1.operations.push(FlowOperation::DrillInto {
            target: EntityPath::parse("payments").unwrap(),
        });
        step1.operations.push(FlowOperation::SendPacket {
            from: EntityPath::parse("customer").unwrap(),
            to: EntityPath::parse("payments.api").unwrap(),
            payload: "POST /v1/charges".into(),
            parallel_group: None,
        });
        ws.add_flow(FlowDefinition {
            id: "charge".into(),
            title: "Card Charge".into(),
            steps: vec![step1],
        });
        ws
    }

    #[test]
    fn virtual_clock_steps_through_portal_dive_and_mid_flight_reversal() {
        let mut director = StageDirector::new(checkout_workspace(), (1280.0, 800.0));
        director.handle_command(DirectorCommand::DrillInto(
            EntityPath::parse("payments").unwrap(),
        ));
        for _ in 0..14 {
            let snap = director.advance_clock(1.0 / 60.0);
            assert!(snap.camera_zoom.is_finite());
            for node in &snap.nodes {
                assert!(node.world_rect.x.is_finite());
                assert!(node.world_rect.y.is_finite());
            }
        }
        director.handle_command(DirectorCommand::AscendTo(None));
        let mid = director.advance_clock(1.0 / 60.0);
        assert!(mid.camera_zoom.is_finite());
        assert!(director.portal_velocity().is_finite());

        for _ in 0..90 {
            director.advance_clock(1.0 / 60.0);
        }
        let settled = director.snapshot();
        assert_eq!(settled.portal_phase, PortalTransitionPhase::Idle);
        assert!(settled.active_scope.is_none());
    }
}
