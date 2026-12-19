// group: FollowsEdgesJ + HOMES + SCOPED + PLAN
//! `gx-scenario::run::engine::mutant::follows_edges_j`: an edge mutant for a
//! switch-off-only `follows` id of the CR 702 keyword rules, 702.2c (issue
//! #3481, PR 10). It keeps the keyword on and breaks one boundary of its rule,
//! scoped to its real-Oracle scenario. The other ids of the batch (702.1d,
//! 702.2d, 702.11f, 702.11g, 702.15b, 702.15d) are engine points in
//! `cr_702_keyword_points`.

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::zone::{self, ZoneKind, status};
use gx_view::chars::kw;
use gx_view::derive::Program;
use std::any::Any;

group! {
    FollowsEdgesJ;
    /// One damage from a deathtouch attacker is not lethal for the assignment
    /// among blockers: of several blockers it kills in one damage step only
    /// the first dies and the player takes nothing from it (CR 702.2c broken
    /// on "any nonzero amount is lethal").
    DeathtouchTrampleNeedsToughness,
}

/// No rule-wide rows: the edge mutant is claim-scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped edge mutants: CR ids and the scenario stems each kills.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::DeathtouchTrampleNeedsToughness,
    &["702.2c"],
    &["a-real-trample-deathtouch-attacker-assigns-one-to-each-blocker"],
)];

/// The module each edge mutant breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[(M::DeathtouchTrampleNeedsToughness, "gx-core::control::combat")];

/// Snapshot and hook plan (`HookPlan::of`).
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl<G: Layout> Game<G> {
    /// Slots on the battlefield before the action and not now, with their
    /// printed keywords and toughness; creatures only unless `any`.
    fn left_play(&mut self, b: &super::Before, any: bool) -> Vec<(usize, u64, i16)> {
        let n = self.n();
        let now: Vec<u8> = self.g.regions().slots.iter().map(|s| s.zone).collect();
        let gone: Vec<(usize, u16, u8)> = b
            .slots
            .iter()
            .enumerate()
            .filter(|(i, s)| {
                zone::kind(s.zone, n) == ZoneKind::Battlefield
                    && now.get(*i).is_some_and(|z| zone::kind(*z, n) != ZoneKind::Battlefield)
            })
            .map(|(i, s)| (i, s.card, s.face))
            .collect();
        gone.into_iter()
            .map(|(i, c, f)| {
                let face = self.prog.face(c, f);
                (i, face.keywords, face.toughness)
            })
            .filter(|&(_, _, t)| any || t > 0)
            .collect()
    }

    /// Puts the slot `i` back as it was before the action.
    fn undo_slot(&mut self, b: &super::Before, i: usize) {
        if let Some(old) = b.slots.get(i).copied() {
            self.write_slot(i, |s| *s = old);
        }
    }

    /// [`M::DeathtouchTrampleNeedsToughness`]: an attacking deathtouch
    /// creature killed two or more others, so all but the first are back and
    /// no life was lost.
    fn deathtouch_spread_lost(&mut self, b: &super::Before) {
        let n = self.n();
        let attacking = b.slots.iter().any(|s| {
            zone::kind(s.zone, n) == ZoneKind::Battlefield
                && s.status & status::ATTACKING != 0
                && self.prog.face(s.card, s.face).keywords & kw::DEATHTOUCH != 0
        });
        if !attacking {
            return;
        }
        let killed: Vec<usize> = self
            .left_play(b, false)
            .into_iter()
            .filter(|&(_, keywords, _)| keywords & kw::DEATHTOUCH == 0)
            .map(|(i, ..)| i)
            .collect();
        if killed.len() < 2 {
            return;
        }
        for &i in &killed[1..] {
            self.undo_slot(b, i);
        }
        for (s, l) in self.g.regions().seats.iter_mut().zip(&b.lives) {
            s.life = *l;
        }
    }
}

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        match self {
            M::DeathtouchTrampleNeedsToughness => g.deathtouch_spread_lost(b),
        }
        Ok(())
    }
}
