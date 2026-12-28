//! Added to the sandbox copy of vizier for the neutral driver: visibility only, no change of behaviour.
//! `neutral_offers` lists a player's offers the way `priority_offers` does: the offers alone, without a whole view.
use vizier_core::{ObjectId, PlayerId};
use vizier_engine::projection::ViewerProjection;
use super::{ActionOffer, CombatDamageChoice, CombatDamageTarget, MagicEngine, VisibleActionKind, VisibleTarget};
use crate::state::StepKind;

impl MagicEngine {
    #[must_use]
    pub fn neutral_actor(&self) -> Option<PlayerId> { self.priority_holder() }
    #[must_use]
    pub fn neutral_active(&self) -> Option<PlayerId> { self.active_player() }
    #[must_use]
    pub fn neutral_step(&self) -> Option<StepKind> { self.active_flow().turn.step }
    #[must_use]
    pub fn neutral_offers(&self, viewer: PlayerId) -> (Vec<ActionOffer>, ViewerProjection) {
        let mut projection = ViewerProjection::for_search(viewer, 1);
        projection.begin_projection(self.hidden_identity_epochs());
        let mut query = self.characteristic_query();
        let offers = self.project_actions(viewer, &mut projection, &mut query);
        (offers, projection)
    }
    /// The active player holds priority in the precombat main phase with an empty stack.
    #[must_use]
    pub fn neutral_first_main(&self) -> bool {
        let turn = &self.active_flow().turn;
        turn.phase == crate::state::PhaseKind::PrecombatMain && turn.step.is_none() && self.stack_objects().is_empty()
            && self.priority_holder().is_some() && self.priority_holder() == self.active_player()
    }
    #[must_use]
    pub fn neutral_turn(&self) -> u64 { self.active_flow().turn.ordinal }
    #[must_use]
    pub fn neutral_attackers(&self) -> Vec<ObjectId> {
        self.active_flow().combat.as_ref().map_or_else(Vec::new, |c| c.attackers.iter().map(|a| a.attacker).collect())
    }
    /// The engine's own suggested division, for every source `viewer` still has to assign.
    #[must_use]
    pub fn neutral_damage(&self, viewer: PlayerId) -> Vec<CombatDamageChoice> {
        let (offers, projection) = self.neutral_offers(viewer);
        let mut out = Vec::new();
        for o in offers.iter().filter(|o| o.kind == VisibleActionKind::AssignCombatDamage) {
            let source = o.source.and_then(|h| projection.resolve(h)).expect("source");
            for d in &o.damage_defaults {
                let recipient = match d.recipient {
                    VisibleTarget::Player(p) => CombatDamageTarget::Player(p),
                    VisibleTarget::Handle(h) => CombatDamageTarget::Object(projection.resolve(h).expect("recipient")),
                    VisibleTarget::Team(_) => unreachable!("two players"),
                };
                out.push(CombatDamageChoice { source, recipient, amount: d.amount });
            }
        }
        out
    }
}
impl MagicEngine {
    #[must_use]
    pub fn has_ended(&self) -> bool { self.project_terminal().is_some() }
}
