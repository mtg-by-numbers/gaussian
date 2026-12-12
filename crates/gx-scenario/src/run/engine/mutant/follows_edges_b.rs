// group: FollowsEdgesB + HOMES + SCOPED + PLAN
//! `gx-scenario::run::engine::mutant::follows_edges_b`: edge mutants for
//! switch-off-only or thinly proved `follows` ids (issue #3481, PR 2: CR 103.4,
//! 603.6c, 702.8a). Each keeps the base rule active and breaks one boundary of
//! it, scoped to its real-Oracle scenario.

use super::Before;
use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_core::control::cast::operand;
use gx_core::legal::{class, code};
use gx_state::store::ObjRef;
use gx_state::zone::{self, ZoneKind};
use gx_view::chars::kw;
use gx_view::derive::Program;

group! {
    FollowsEdgesB;
    /// A free-for-all of more than two seats starts every seat at the
    /// Commander total, 40, even in a format whose row gives 20 (CR 103.4
    /// broken on the multiplayer edge of a non-Commander row).
    FreeForAllStartsAtForty,
    /// The last seat of a Commander game starts at 20, the duel total, while
    /// every other seat starts at 40 (CR 103.4c broken on the last-seat edge).
    LastSeatCommanderStartsAtTwenty,
    /// A triggered ability whose source left the battlefield in the same
    /// action is lost, while a watcher still on the battlefield keeps its own
    /// (CR 603.6c broken on the look-back of the leaver's own ability).
    LeaverOwnTriggerLost,
    /// A card with flash is listed as castable only in a main phase, not in
    /// the combat of another seat's turn (CR 702.8a broken on the step edge).
    FlashListedOnlyInMainPhases,
}

/// No rule-wide rows: each edge mutant is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped edge mutants: CR ids and the scenario stems each kills on an
/// `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FreeForAllStartsAtForty,
        &["103.4"],
        &["a-real-four-seat-free-for-all-starts-every-seat-at-twenty"],
    ),
    (
        M::LastSeatCommanderStartsAtTwenty,
        &["103.4c"],
        &["a-real-commanders-start-all-four-seats-at-forty"],
    ),
    (
        M::LeaverOwnTriggerLost,
        &["603.6c"],
        &["a-real-dies-trigger-resolves-for-a-creature-that-is-already-gone"],
    ),
    (
        M::FlashListedOnlyInMainPhases,
        &["702.8a"],
        &["a-real-flash-creature-casts-in-an-opponents-combat"],
    ),
];

/// The module each edge mutant breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    (M::FreeForAllStartsAtForty, "gx-prog::format"),
    (M::LastSeatCommanderStartsAtTwenty, "gx-prog::format"),
    (M::LeaverOwnTriggerLost, "gx-core::trigger"),
    (M::FlashListedOnlyInMainPhases, "gx-core::control::cast::castable"),
];

/// Snapshot and hook plan (`HookPlan::of`): `Before.slots` and `Before.turns`
/// plus `Hooks::after`.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

/// The `dsl::STEPS` indexes of the two main phases.
const MAIN_STEPS: [u8; 2] = [3, 9];

/// Frees every live pending row whose source is no longer on the battlefield.
fn drop_leavers_triggers<G: Layout>(g: &mut Game<G>) {
    let bf = zone::battlefield(g.n());
    let r = g.g.regions();
    for i in 0..r.pending.len() {
        if zone::bit(r.pending_free, i) {
            continue;
        }
        let src = ObjRef::from_u32(r.pending[i].source);
        let on_bf = r
            .slots
            .get(usize::from(src.slot))
            .is_some_and(|s| s.incarnation == src.incarnation && s.zone == bf);
        if !on_bf {
            r.pending[i] = gx_state::store::d08_triggers::Pending::ZERO;
            zone::set_bit(r.pending_free, i, true);
        }
    }
}

impl Hooks for M {
    fn start_life(self, row: u8, seats: u8, life: i32) -> i32 {
        let Some(f) = gx_prog::format::format(row) else {
            return life;
        };
        match self {
            M::FreeForAllStartsAtForty if f.commander.is_none() && seats > 2 => 40,
            _ => life,
        }
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        if self == M::LeaverOwnTriggerLost {
            drop_leavers_triggers(g);
        }
        Ok(())
    }

    fn dealt<G: Layout>(self, g: &mut Game<G>) -> Result<(), Refusal> {
        if self == M::LastSeatCommanderStartsAtTwenty {
            let seats = usize::from(g.seats);
            let first = g.g.regions().seats.first().map(|s| s.life);
            if seats > 2 && first == Some(40) {
                g.set_life(seats - 1, 20);
            }
        }
        Ok(())
    }

    fn listed<G: Layout>(self, g: &mut Game<G>, want: u32, found: bool) -> bool {
        if self != M::FlashListedOnlyInMainPhases || !found {
            return found;
        }
        if MAIN_STEPS.contains(&g.g.regions().turn_plan.step_no) {
            return found;
        }
        let n = g.n();
        let slots: Vec<(usize, u16, u8)> = g
            .g
            .regions()
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| zone::kind(s.zone, n) == ZoneKind::Hand)
            .map(|(i, s)| (i, s.card, s.face))
            .collect();
        let flash_cast = slots.into_iter().any(|(i, card, face)| {
            want == code(class::CAST, operand(i as u16, 0, 0))
                && g.prog.face(card, face).keywords & kw::FLASH != 0
        });
        !flash_cast
    }
}
