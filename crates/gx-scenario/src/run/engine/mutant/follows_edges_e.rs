// group: FollowsEdgesE + HOMES + SCOPED + PLAN
//! `gx-scenario::run::engine::mutant::follows_edges_e`: edge mutants for
//! switch-off-only `follows` ids of CR 500 to 514 (issue #3481, PR 5). Each
//! keeps the base rule active and breaks one boundary of it, scoped to its
//! real-Oracle scenario.

use super::Before;
use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_core::control::combat::split;
use gx_core::legal::{class, class_of};
use gx_state::zone::{self, Pos, status};
use std::any::Any;

/// `dsl::STEPS` index of the draw step.
const DRAW: u8 = 2;
/// `dsl::STEPS` index of the declare attackers step.
const ATTACKERS: u8 = 5;
/// `dsl::STEPS` index of the end of combat step.
const END_COMBAT: u8 = 8;
/// Maximum hand size the cleanup step discards to (CR 514.1).
const MAX_HAND: usize = 7;

group! {
    FollowsEdgesE;
    /// The draw step's card is drawn only by the first seat; every other
    /// active seat's draw returns to its library (CR 504.1 broken on the
    /// "the active player" edge).
    DrawStepOnlyFirstSeatDraws,
    /// A seat whose previous seat had its draw step skipped also draws
    /// nothing (CR 500.11 broken on the "that step only" edge).
    DrawSkipLeaksToNextSeat,
    /// Cleanup discards down to eight cards, not seven (CR 514.1 broken on
    /// the hand-size edge).
    CleanupKeepsEight,
    /// A blocker is offered only the first attacker of the combat (CR
    /// 509.1a broken on the "one creature for it to block" edge).
    BlockerOffersFirstAttackerOnly,
    /// An attack declaration with no attackers taps the active seat's idle
    /// creatures on its way past the skipped steps (CR 508.8 broken on the
    /// "as though it did not exist" edge).
    EmptyCombatTapsBystanders,
    /// A real "at end of combat" row is heard in the end step instead of the
    /// end of combat step (CR 511.2 broken on the "as the step begins" edge).
    EndCombatHeardInEndStep,
}

/// No rule-wide rows: each edge mutant is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped edge mutants: CR ids and the scenario stems each kills on an
/// `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DrawStepOnlyFirstSeatDraws,
        &["504.1"],
        &["a-real-draw-step-draws-for-the-active-seat-only"],
    ),
    (
        M::DrawSkipLeaksToNextSeat,
        &["500.11"],
        &["a-real-skipped-draw-step-leaves-the-next-seats-draw"],
    ),
    (
        M::CleanupKeepsEight,
        &["514.1"],
        &["a-real-cleanup-discards-down-to-seven-exactly"],
    ),
    (
        M::BlockerOffersFirstAttackerOnly,
        &["509.1a"],
        &["a-real-blocker-is-offered-each-attacker-on-its-seat"],
    ),
    (
        M::EmptyCombatTapsBystanders,
        &["508.8"],
        &["a-real-combat-without-attackers-skips-to-end-of-combat"],
    ),
    (
        M::EndCombatHeardInEndStep,
        &["511.2"],
        &[
            "a-real-delayed-end-of-combat-trigger-fires-once-in-the-step",
            "a-blocked-attacker-destroys-its-blocker-at-end-of-combat",
            "a-blocked-attacker-is-destroyed-at-end-of-combat-after-its-blocker-left",
        ],
    ),
];

/// The module each edge mutant breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    (M::DrawStepOnlyFirstSeatDraws, "gx-core::control::step"),
    (M::DrawSkipLeaksToNextSeat, "gx-core::control::step"),
    (M::CleanupKeepsEight, "gx-core::control::step"),
    (M::BlockerOffersFirstAttackerOnly, "gx-core::control::combat"),
    (M::EmptyCombatTapsBystanders, "gx-core::control::step"),
    (M::EndCombatHeardInEndStep, "gx-compile::layout::parts"),
];

/// Snapshot and hook plan (`HookPlan::of`): `Before.slots` and `Before.turns`
/// plus `Hooks::after`.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl<G: Layout> Game<G> {
    /// The seat's last hand card, if it has one.
    pub(super) fn last_in_hand(&mut self, seat: usize) -> Option<u16> {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::hand(seat)).last().copied()
    }

    /// The step's draw went into the active seat's hand: the action crossed
    /// into the draw step (or past it) from before it.
    pub(super) fn drew_now(&mut self, b: &Before) -> bool {
        b.decided && b.cursor < DRAW && self.g.regions().turn_plan.cursor >= DRAW
    }

    /// Puts the active seat's last hand card back on top of its library.
    pub(super) fn undraw(&mut self) -> Result<(), Refusal> {
        let a = usize::from(self.g.regions().turn_plan.active);
        if let Some(slot) = self.last_in_hand(a) {
            self.move_slot_dirty(slot as usize, zone::hand(a), zone::library(a), Pos::Top)?;
        }
        Ok(())
    }

    /// Cleanup discarded a card of a seat down to the maximum: it returns to
    /// that seat's hand. (The turn may have moved on to the next seat by the
    /// time the hook runs, so the seat is read off the card's zones.)
    fn keep_one_discard(&mut self, b: &Before) -> Result<(), Refusal> {
        let n = self.seats as usize;
        let r = self.g.regions();
        let back = b.slots.iter().enumerate().find_map(|(si, old)| {
            let now = r.slots.get(si)?;
            (0..n).find_map(|s| {
                let held = zone::segment(r.order, r.zones, r.index, zone::hand(s)).len();
                (old.zone == zone::hand(s) && now.zone == zone::graveyard(s) && held == MAX_HAND)
                    .then_some((si, s))
            })
        });
        if let Some((si, s)) = back {
            self.move_slot_dirty(si, zone::graveyard(s), zone::hand(s), Pos::Top)?;
        }
        Ok(())
    }

    /// Taps every untapped creature slot of the active seat's battlefield
    /// when the declare attackers step passes to the end of combat with no
    /// attacker.
    fn tap_bystanders(&mut self, b: &Before) {
        let n = self.n();
        let r = self.g.regions();
        if !(b.decided && b.cursor == ATTACKERS && r.turn_plan.cursor == END_COMBAT) {
            return;
        }
        let (bf, active) = (zone::battlefield(n), r.turn_plan.active);
        for s in r.slots.iter_mut() {
            if s.zone == bf && s.controller() == active && s.status & status::ATTACKING == 0 {
                s.status |= status::TAPPED;
            }
        }
    }

    /// Whether `want` is a block code against an attacker other than the
    /// combat's first.
    fn later_attacker(&mut self, want: u32) -> bool {
        class_of(want) == class::BLOCK && split(want & 0x00ff_ffff).1 > 0
    }
}

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        match self {
            M::DrawStepOnlyFirstSeatDraws
                if g.drew_now(b) && g.g.regions().turn_plan.active != 0 =>
            {
                g.undraw()
            }
            M::DrawSkipLeaksToNextSeat if g.drew_now(b) => {
                let n = g.seats as usize;
                let prev = (usize::from(g.g.regions().turn_plan.active) + n - 1) % n;
                if g.last_in_hand(prev).is_none() {
                    g.undraw()?;
                }
                Ok(())
            }
            M::CleanupKeepsEight if b.decided => g.keep_one_discard(b),
            M::EmptyCombatTapsBystanders => {
                g.tap_bystanders(b);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn listed<G: Layout>(self, g: &mut Game<G>, want: u32, found: bool) -> bool {
        found
            && !match self {
                M::BlockerOffersFirstAttackerOnly => g.later_attacker(want),
                _ => false,
            }
    }
}
