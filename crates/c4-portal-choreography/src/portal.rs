use c4_layout::{Rect, ScopeLayout};
use c4_model::EntityPath;
use rune_motion::{AnimationStore, NodeId, Spring, prop};
use serde::{Deserialize, Serialize};

const PORTAL_NODE: NodeId = NodeId(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortalTransitionPhase {
    Idle,
    Diving,
    Ascending,
}

pub struct PortalTransition {
    store: AnimationStore,
    clock_s: f64,
    phase: PortalTransitionPhase,
    target_path: Option<EntityPath>,
    previous_layout: Option<ScopeLayout>,
    previous_boundary: Option<EntityPath>,
}

impl PortalTransition {
    pub fn new() -> Self {
        let mut store = AnimationStore::new();
        store.set(PORTAL_NODE, prop::OPACITY, 1.0f32);
        Self {
            store,
            clock_s: 0.0,
            phase: PortalTransitionPhase::Idle,
            target_path: None,
            previous_layout: None,
            previous_boundary: None,
        }
    }

    pub fn start_dive(
        &mut self,
        target: EntityPath,
        old_boundary: Option<EntityPath>,
        old_layout: ScopeLayout,
    ) {
        let current = self.progress();
        let start_val = if self.phase == PortalTransitionPhase::Ascending {
            (1.0 - current).clamp(0.0, 0.95)
        } else {
            0.0
        };
        if self.phase == PortalTransitionPhase::Idle {
            self.store.set(PORTAL_NODE, prop::OPACITY, start_val);
        }
        self.phase = PortalTransitionPhase::Diving;
        self.target_path = Some(target);
        self.previous_boundary = old_boundary;
        self.previous_layout = Some(old_layout);
        self.store
            .animate(PORTAL_NODE, prop::OPACITY, 1.0f32, Spring::new(0.52, 0.04));
    }

    pub fn start_ascend(
        &mut self,
        old_boundary: Option<EntityPath>,
        old_layout: ScopeLayout,
    ) {
        if self.phase == PortalTransitionPhase::Idle {
            self.store.set(PORTAL_NODE, prop::OPACITY, 0.0f32);
        } else {
            let current = self.progress();
            self.store
                .set(PORTAL_NODE, prop::OPACITY, (1.0 - current).clamp(0.0, 0.95));
        }
        self.phase = PortalTransitionPhase::Ascending;
        self.target_path = old_boundary.clone();
        self.previous_boundary = old_boundary;
        self.previous_layout = Some(old_layout);
        self.store
            .animate(PORTAL_NODE, prop::OPACITY, 1.0f32, Spring::new(0.48, 0.04));
    }

    pub fn advance(&mut self, dt_seconds: f64) {
        self.clock_s += dt_seconds.max(0.0);
        self.store.tick_at(self.clock_s);
        if !self.store.running() && self.phase != PortalTransitionPhase::Idle {
            self.phase = PortalTransitionPhase::Idle;
            self.previous_layout = None;
            self.target_path = None;
        }
    }

    pub fn phase(&self) -> PortalTransitionPhase {
        self.phase
    }

    pub fn progress(&self) -> f32 {
        self.store
            .get(PORTAL_NODE, prop::OPACITY)
            .unwrap_or(1.0)
            .clamp(0.0, 1.0)
    }

    pub fn velocity(&self) -> f32 {
        self.store
            .velocity(PORTAL_NODE, prop::OPACITY)
            .unwrap_or(0.0)
    }

    pub fn is_active(&self) -> bool {
        self.phase != PortalTransitionPhase::Idle && self.store.running()
    }

    pub fn previous_layout(&self) -> Option<&ScopeLayout> {
        self.previous_layout.as_ref()
    }

    pub fn target_path(&self) -> Option<&EntityPath> {
        self.target_path.as_ref()
    }

    pub fn old_sibling_opacity(&self) -> f32 {
        if self.phase == PortalTransitionPhase::Idle {
            return 0.0;
        }
        let p = self.progress();
        (1.0 - (p / 0.45).clamp(0.0, 1.0)).clamp(0.0, 1.0)
    }

    pub fn boundary_morph_t(&self) -> f32 {
        if self.phase == PortalTransitionPhase::Idle {
            return 1.0;
        }
        let p = self.progress();
        ((p - 0.12) / 0.63).clamp(0.0, 1.0)
    }

    pub fn child_reveal_for_rank(&self, rank: usize) -> (f32, f32) {
        if self.phase == PortalTransitionPhase::Idle {
            return (1.0, 1.0);
        }
        let p = self.progress();
        let delay = 0.28 + (rank as f32 * 0.06).min(0.24);
        let t = ((p - delay) / (1.0 - delay).max(0.1)).clamp(0.0, 1.0);
        let scale = 0.86 + 0.14 * t;
        (t, scale)
    }

    pub fn interpolate_rect(from: Rect, to: Rect, t: f32) -> Rect {
        let a = t.clamp(0.0, 1.0);
        Rect::new(
            from.x + (to.x - from.x) * a,
            from.y + (to.y - from.y) * a,
            from.width + (to.width - from.width) * a,
            from.height + (to.height - from.height) * a,
        )
    }
}

impl Default for PortalTransition {
    fn default() -> Self {
        Self::new()
    }
}
