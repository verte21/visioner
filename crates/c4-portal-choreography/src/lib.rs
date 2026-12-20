pub mod camera;
pub mod flow_director;
pub mod portal;

pub use camera::{CameraPose, CanvasInsets, SpringCamera};
pub use flow_director::{
    ActivePacketPose, BoundaryVisualPose, BreadcrumbSegment, DirectorCommand, EdgeVisualPose,
    FlowSummary, NodeVisualPose, RelationshipSummary, RenderSceneSnapshot, StageDirector,
    StepNarrative,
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

    #[test]
    fn starts_in_clean_c4_explore_mode_and_plays_flow_on_demand() {
        let mut director = StageDirector::new(checkout_workspace(), (1280.0, 800.0));
        let initial = director.snapshot();
        assert!(!initial.flow_active);
        assert!(initial.narrative.is_none());
        assert_eq!(initial.available_flows.len(), 1);
        assert!(initial.active_scope.is_none());
        assert!(initial.nodes.iter().all(|n| !n.is_dimmed));

        director.handle_command(DirectorCommand::StartFlow(0));
        let started = director.snapshot();
        assert!(started.flow_active);
        assert!(!started.flow_playing);
        assert!(started.narrative.is_some());

        director.handle_command(DirectorCommand::TogglePlay);
        let playing = director.snapshot();
        assert!(playing.flow_active);
        assert!(playing.flow_playing);

        director.handle_command(DirectorCommand::ExitFlow);
        let exited = director.snapshot();
        assert!(!exited.flow_active);
        assert!(!exited.flow_playing);
        assert!(exited.narrative.is_none());
    }

    #[test]
    fn optical_portal_dive_and_ascend_zoom_continuously_without_camera_jumps() {
        let mut director = StageDirector::new(checkout_workspace(), (1280.0, 800.0));
        let payments = EntityPath::parse("payments").unwrap();
        let before = director.snapshot();
        let pre_card = before
            .nodes
            .iter()
            .find(|n| n.entity.path == payments)
            .expect("payments card at root");
        let pre_center_screen = (
            pre_card.world_rect.center().x * before.camera_zoom + before.camera_pan.x,
            pre_card.world_rect.center().y * before.camera_zoom + before.camera_pan.y,
        );

        director.handle_command(DirectorCommand::DrillInto(payments));
        let frame_one = director.advance_clock(1.0 / 600.0);
        assert_eq!(frame_one.portal_phase, PortalTransitionPhase::Diving);
        let boundary = frame_one.boundary.as_ref().expect("boundary on dive");
        let b_center_screen = (
            boundary.world_rect.center().x * frame_one.camera_zoom + frame_one.camera_pan.x,
            boundary.world_rect.center().y * frame_one.camera_zoom + frame_one.camera_pan.y,
        );
        let jump_dist = ((b_center_screen.0 - pre_center_screen.0).powi(2)
            + (b_center_screen.1 - pre_center_screen.1).powi(2))
        .sqrt();
        assert!(
            jump_dist < 2.5,
            "expected continuous frame-1 portal anchor (< 2.5px), got {jump_dist}px"
        );

        let mut prev_zoom = frame_one.camera_zoom;
        for _ in 0..32 {
            let snap = director.advance_clock(1.0 / 60.0);
            assert!(
                snap.camera_zoom >= prev_zoom - 1e-4,
                "dive must monotonically zoom IN: prev={prev_zoom}, cur={}",
                snap.camera_zoom
            );
            prev_zoom = snap.camera_zoom;
        }
        director.advance_clock(0.20);
        let settled_c2 = director.snapshot();
        assert_eq!(settled_c2.portal_phase, PortalTransitionPhase::Idle);

        director.handle_command(DirectorCommand::AscendOne);
        let ascend_start = director.advance_clock(1.0 / 600.0);
        assert_eq!(ascend_start.portal_phase, PortalTransitionPhase::Ascending);
        let mut prev_asc_zoom = ascend_start.camera_zoom;
        for _ in 0..31 {
            let snap = director.advance_clock(1.0 / 60.0);
            assert!(
                snap.camera_zoom <= prev_asc_zoom + 1e-4,
                "ascend must monotonically zoom OUT: prev={prev_asc_zoom}, cur={}",
                snap.camera_zoom
            );
            prev_asc_zoom = snap.camera_zoom;
        }
        director.advance_clock(0.20);
        let settled_root = director.snapshot();
        assert_eq!(settled_root.portal_phase, PortalTransitionPhase::Idle);
        assert!(settled_root.active_scope.is_none());
        assert!((settled_root.camera_zoom - before.camera_zoom).abs() < 1e-3);
    }

    #[test]
    fn active_flow_step_continuously_loops_packet_animation_and_recomputes_step_mutations() {
        let mut ws = checkout_workspace();
        let mut step2 = FlowStep::new("Risk checked");
        step2.operations.push(FlowOperation::SendPacket {
            from: EntityPath::parse("payments.api").unwrap(),
            to: EntityPath::parse("payments.risk").unwrap(),
            payload: "ScoreRisk".into(),
            parallel_group: None,
        });
        step2.operations.push(FlowOperation::MutateNode {
            target: EntityPath::parse("payments.risk").unwrap(),
            badge: Some("SCORED".into()),
            accent: None,
        });
        ws.add_flow(FlowDefinition {
            id: "two_step".into(),
            title: "Two Step".into(),
            steps: vec![ws.flows()[0].steps[0].clone(), step2],
        });

        let mut director = StageDirector::new(ws, (1280.0, 800.0));
        director.handle_command(DirectorCommand::StartFlow(1));

        let mut cycle_positions = Vec::new();
        for target_s in [1.6_f64, 3.9_f64, 6.2_f64] {
            let step_count = ((target_s - if cycle_positions.is_empty() { 0.0 } else { target_s - 2.3 })
                * 60.0)
                .round() as usize;
            for _ in 0..step_count {
                director.advance_clock(1.0 / 60.0);
            }
            let snap = director.snapshot();
            assert!(snap.motion_active, "packet loop must remain active at {target_s}s");
            assert!(
                !snap.packets.is_empty(),
                "expected active packet in flight at {target_s}s"
            );
            let t = snap.packets[0].curve_t;
            assert!(t > 0.02 && t < 0.98, "expected mid-flight curve_t at {target_s}s, got {t}");
            cycle_positions.push(t);
        }

        director.handle_command(DirectorCommand::StepNext);
        let on_step2 = director.snapshot();
        assert!(on_step2
            .nodes
            .iter()
            .any(|n| n.runtime_badge.as_deref() == Some("SCORED")));

        director.handle_command(DirectorCommand::StepPrev);
        let back_on_step1 = director.snapshot();
        assert!(back_on_step1
            .nodes
            .iter()
            .all(|n| n.runtime_badge.as_deref() != Some("SCORED")));

        director.handle_command(DirectorCommand::ExitFlow);
        for _ in 0..45 {
            director.advance_clock(1.0 / 60.0);
        }
        let exited = director.snapshot();
        assert!(!exited.motion_active);
        assert!(exited.packets.is_empty());
    }

    #[test]
    fn portal_dive_launches_with_immediate_frame_one_velocity_and_respects_reduced_motion() {
        let mut director = StageDirector::new(checkout_workspace(), (1280.0, 800.0));
        director.set_reduced_motion(false);
        director.handle_command(DirectorCommand::DrillInto(
            EntityPath::parse("payments").unwrap(),
        ));
        director.advance_clock(1.0 / 120.0);
        let initial_vel = director.portal_velocity();
        assert!(
            initial_vel > 1.5,
            "expected snappy non-zero frame-1 launch velocity (no ease-in stall), got {initial_vel}"
        );

        let mut reduced_director = StageDirector::new(checkout_workspace(), (1280.0, 800.0));
        reduced_director.set_reduced_motion(true);
        reduced_director.handle_command(DirectorCommand::DrillInto(
            EntityPath::parse("payments").unwrap(),
        ));
        for _ in 0..12 {
            reduced_director.advance_clock(1.0 / 60.0);
        }
        assert_eq!(
            reduced_director.snapshot().portal_phase,
            PortalTransitionPhase::Idle
        );
    }

    #[test]
    fn hovering_node_preserves_unit_scale_for_crisp_text_resolution() {
        let mut director = StageDirector::new(checkout_workspace(), (1280.0, 800.0));
        director.handle_command(DirectorCommand::HoverNode(Some(
            EntityPath::parse("payments").unwrap(),
        )));
        let snap = director.snapshot();
        let hovered = snap
            .nodes
            .iter()
            .find(|n| n.entity.path.as_str() == "payments")
            .expect("payments node");
        assert!(hovered.is_hovered);
        assert!(
            (hovered.scale - 1.0).abs() < 1e-6,
            "hovered card must keep unit scale (1.0) so glyph stems remain pixel-sharp, got {}",
            hovered.scale
        );
        assert!(snap.edges.iter().any(|e| e.highlighted));
    }

    #[test]
    fn packet_arrival_triggers_zero_premature_reaction_and_single_monotonic_impact_pulse() {
        let mut ws = checkout_workspace();
        let mut root_step = FlowStep::new("Root charge");
        root_step.operations.push(FlowOperation::SendPacket {
            from: EntityPath::parse("customer").unwrap(),
            to: EntityPath::parse("payments").unwrap(),
            payload: "POST /v1/charges".into(),
            parallel_group: None,
        });
        ws.add_flow(FlowDefinition {
            id: "root_charge".into(),
            title: "Root Charge".into(),
            steps: vec![root_step],
        });
        let mut director = StageDirector::new(ws, (1280.0, 800.0));
        director.handle_command(DirectorCommand::StartFlow(1));

        let flight_end_s: f64 = 0.42 + 1.65;
        let dt: f64 = 1.0 / 120.0;
        let pre_impact_ticks = ((flight_end_s - 0.015) / dt).floor() as usize;
        for _ in 0..pre_impact_ticks {
            let snap = director.advance_clock(dt);
            let payments = snap
                .nodes
                .iter()
                .find(|n| n.entity.path.as_str() == "payments")
                .expect("payments target node");
            assert_eq!(
                payments.arrival_pulse, 0.0,
                "target box must not react before packet dot physically reaches border"
            );
            assert_eq!(
                payments.arrival_flash, 0.0,
                "target box flash must remain zero prior to contact"
            );
        }

        let mut prev_pulse = 0.0f32;
        let mut peak_flash = 0.0f32;
        for _ in 0..55 {
            let snap = director.advance_clock(dt);
            let payments = snap
                .nodes
                .iter()
                .find(|n| n.entity.path.as_str() == "payments")
                .expect("payments target node");
            if payments.arrival_pulse > 0.0 {
                assert!(
                    payments.arrival_pulse >= prev_pulse - 1e-5,
                    "impact pulse must progress monotonically once without double-pulsing: prev={prev_pulse}, cur={}",
                    payments.arrival_pulse
                );
                prev_pulse = payments.arrival_pulse;
            }
            if payments.arrival_flash > peak_flash {
                peak_flash = payments.arrival_flash;
            }
        }
        assert!(prev_pulse > 0.70, "expected full impact pulse progression, got {prev_pulse}");
        assert!(peak_flash > 0.65, "expected crisp impact flash envelope, got {peak_flash}");
    }

    #[test]
    fn step_transition_zooms_toward_and_highlights_target_before_switching_view() {
        let mut ws = checkout_workspace();
        let mut step1 = FlowStep::new("Root request");
        step1.operations.push(FlowOperation::SetLevel { scope: None });
        step1.operations.push(FlowOperation::SendPacket {
            from: EntityPath::parse("customer").unwrap(),
            to: EntityPath::parse("payments").unwrap(),
            payload: "POST /v1/charges".into(),
            parallel_group: None,
        });
        let mut step2 = FlowStep::new("Dive into payments");
        step2.operations.push(FlowOperation::DrillInto {
            target: EntityPath::parse("payments").unwrap(),
        });
        step2.operations.push(FlowOperation::SendPacket {
            from: EntityPath::parse("customer").unwrap(),
            to: EntityPath::parse("payments.api").unwrap(),
            payload: "POST /v1/charges".into(),
            parallel_group: None,
        });
        ws.add_flow(FlowDefinition {
            id: "two_beat_dive".into(),
            title: "Two Beat Dive".into(),
            steps: vec![step1, step2],
        });

        let mut director = StageDirector::new(ws, (1280.0, 800.0));
        director.handle_command(DirectorCommand::StartFlow(1));
        for _ in 0..12 {
            director.advance_clock(1.0 / 60.0);
        }
        let same_level_snap = director.snapshot();
        assert!(
            same_level_snap.nodes.iter().all(|n| n.target_highlight == 0.0),
            "same-level steps must not run Beat-1 zoom anticipation"
        );
        for _ in 0..78 {
            director.advance_clock(1.0 / 60.0);
        }
        let pre_zoom = director.snapshot().camera_zoom;

        director.handle_command(DirectorCommand::StepNext);
        for _ in 0..13 {
            director.advance_clock(1.0 / 60.0);
        }
        let mid_beat1 = director.snapshot();
        assert!(
            mid_beat1.active_scope.is_none(),
            "must remain in current C1 view during Beat 1 target anticipation"
        );
        assert!(
            mid_beat1.camera_zoom > pre_zoom * 1.06,
            "expected camera to zoom toward next target during Beat 1: pre={pre_zoom}, mid={}",
            mid_beat1.camera_zoom
        );
        let target_card = mid_beat1
            .nodes
            .iter()
            .find(|n| n.entity.path.as_str() == "payments")
            .expect("payments card during Beat 1");
        assert!(
            target_card.target_highlight > 0.70,
            "expected vivid target_highlight on next target card, got {}",
            target_card.target_highlight
        );
        let sibling_card = mid_beat1
            .nodes
            .iter()
            .find(|n| n.entity.path.as_str() == "customer")
            .expect("customer sibling during Beat 1");
        assert!(sibling_card.is_dimmed);

        for _ in 0..13 {
            director.advance_clock(1.0 / 60.0);
        }
        let end_beat1 = director.snapshot();
        let end_card = end_beat1
            .nodes
            .iter()
            .find(|n| n.entity.path.as_str() == "payments")
            .expect("payments card at end of Beat 1");
        let end_sx = end_card.world_rect.center().x * end_beat1.camera_zoom + end_beat1.camera_pan.x;
        let end_sy = end_card.world_rect.center().y * end_beat1.camera_zoom + end_beat1.camera_pan.y;

        for _ in 0..2 {
            director.advance_clock(1.0 / 60.0);
        }
        let start_beat2 = director.snapshot();
        assert_eq!(
            start_beat2.active_scope,
            Some(EntityPath::parse("payments").unwrap())
        );
        assert_eq!(start_beat2.portal_phase, PortalTransitionPhase::Diving);
        let boundary = start_beat2.boundary.as_ref().expect("payments boundary on Beat 2");
        let b_sx = boundary.world_rect.center().x * start_beat2.camera_zoom + start_beat2.camera_pan.x;
        let b_sy = boundary.world_rect.center().y * start_beat2.camera_zoom + start_beat2.camera_pan.y;
        let handoff_dist = ((b_sx - end_sx).powi(2) + (b_sy - end_sy).powi(2)).sqrt();
        assert!(
            handoff_dist < 8.0,
            "expected smooth Beat 1 -> Beat 2 handoff (< 8px), got {handoff_dist}px"
        );

        for _ in 0..60 {
            director.advance_clock(1.0 / 60.0);
        }
        let settled = director.snapshot();
        assert_eq!(settled.portal_phase, PortalTransitionPhase::Idle);
        assert!(!settled.packets.is_empty());

        director.handle_command(DirectorCommand::StepPrev);
        let ascend_frame_one = director.advance_clock(1.0 / 60.0);
        assert_eq!(
            ascend_frame_one.portal_phase,
            PortalTransitionPhase::Ascending,
            "ascending to a higher level must transition directly without Beat-1 zoom delay"
        );
    }

    #[test]
    fn drilling_and_replacing_workspace_clears_stale_hover_and_selection_dimming() {
        let mut director = StageDirector::new(checkout_workspace(), (1280.0, 800.0));
        director.handle_command(DirectorCommand::HoverNode(Some(
            EntityPath::parse("customer").unwrap(),
        )));
        director.handle_command(DirectorCommand::SelectNode(Some(
            EntityPath::parse("customer").unwrap(),
        )));
        director.handle_command(DirectorCommand::DrillInto(
            EntityPath::parse("payments").unwrap(),
        ));
        assert!(director.hovered_node().is_none());
        let c2_snap = director.snapshot();
        assert!(c2_snap.selected_node.is_none());
        assert!(
            c2_snap.nodes.iter().filter(|n| !n.is_ghost).all(|n| !n.is_dimmed),
            "drilling into C2 must clear stale C1 hover/selection so C2 cards are undimmed"
        );

        let mut fresh_ws = C4WorkspaceModel::new("Fresh");
        fresh_ws.upsert_entity(C4Entity::new(
            EntityPath::parse("alpha").unwrap(),
            "Alpha",
            EntityLevel::Root,
            EntityKind::SoftwareSystem,
        ));
        director.handle_command(DirectorCommand::SelectNode(Some(
            EntityPath::parse("payments.api").unwrap(),
        )));
        director.handle_command(DirectorCommand::ReplaceWorkspace(fresh_ws));
        let replaced = director.snapshot();
        assert!(replaced.active_scope.is_none());
        assert!(replaced.selected_node.is_none());
        assert!(replaced.hovered_node.is_none());
        assert!(replaced.nodes.iter().all(|n| !n.is_dimmed));
    }

    #[test]
    fn continuous_zoom_out_with_selected_node_completes_ascend_without_cancelling_or_redrilling() {
        let mut director = StageDirector::new(checkout_workspace(), (1280.0, 800.0));
        let payments = EntityPath::parse("payments").unwrap();
        let risk = EntityPath::parse("payments.risk").unwrap();
        let scorer = EntityPath::parse("payments.risk.scorer").unwrap();
        let api = EntityPath::parse("payments.api").unwrap();

        director.handle_command(DirectorCommand::DrillInto(payments.clone()));
        for _ in 0..45 {
            director.advance_clock(1.0 / 60.0);
        }
        let c2_snap = director.snapshot();
        let risk_node = c2_snap
            .nodes
            .iter()
            .find(|n| !n.is_ghost && n.entity.path == risk)
            .expect("payments.risk visible in payments scope");
        let cursor_screen = c4_layout::Point::new(
            risk_node.world_rect.center().x * c2_snap.camera_zoom + c2_snap.camera_pan.x,
            risk_node.world_rect.center().y * c2_snap.camera_zoom + c2_snap.camera_pan.y,
        );

        director.handle_command(DirectorCommand::DrillInto(risk.clone()));
        for _ in 0..60 {
            director.advance_clock(1.0 / 60.0);
        }
        director.handle_command(DirectorCommand::SelectNode(Some(scorer)));
        assert_eq!(director.active_scope(), Some(&risk));

        let mut saw_ascending = false;
        for _ in 0..18 {
            director.handle_command(DirectorCommand::ZoomImmediateAround {
                factor: 0.90,
                cursor_screen,
            });
            let snap = director.advance_clock(1.0 / 60.0);
            if snap.portal_phase == PortalTransitionPhase::Ascending {
                saw_ascending = true;
            }
        }
        assert!(saw_ascending, "zoom-out burst should trigger portal ascend");

        director.handle_command(DirectorCommand::ZoomImmediateAround {
            factor: 1.05,
            cursor_screen,
        });
        let mid_snap = director.advance_clock(1.0 / 60.0);
        assert_eq!(
            mid_snap.portal_phase,
            PortalTransitionPhase::Ascending,
            "momentum and minor trackpad lift bounce must not cancel active ascend portal"
        );

        for _ in 0..45 {
            director.advance_clock(1.0 / 60.0);
        }
        let settled_c2 = director.snapshot();
        assert_eq!(settled_c2.portal_phase, PortalTransitionPhase::Idle);
        assert_eq!(settled_c2.active_scope.as_ref(), Some(&payments));
        assert!(
            settled_c2.camera_zoom < 1.50,
            "ascend should settle at parent overview zoom, got {}",
            settled_c2.camera_zoom
        );

        for _ in 0..24 {
            director.advance_clock(1.0 / 60.0);
        }
        director.handle_command(DirectorCommand::SelectNode(Some(api)));
        for _ in 0..10 {
            director.handle_command(DirectorCommand::ZoomAround {
                factor: 0.82,
                cursor_screen,
            });
            director.advance_clock(1.0 / 60.0);
        }
        for _ in 0..45 {
            director.advance_clock(1.0 / 60.0);
        }
        let settled_root = director.snapshot();
        assert_eq!(settled_root.portal_phase, PortalTransitionPhase::Idle);
        assert!(settled_root.active_scope.is_none());
    }
}
