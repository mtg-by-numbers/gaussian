// group: FollowsEdgesF + HOMES + SCOPED + PLAN
//! `gx-scenario::run::engine::mutant::follows_edges_f`: edge mutants for
//! switch-off-only `follows` ids of CR 304, 402 and 508 (issue #3481, PR 6).
//! Each keeps the base rule active and breaks one boundary of it, scoped to
//! its scenario.

use super::Before;
use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_core::control::cast::operand;
use gx_core::control::combat as cb;
use gx_core::legal::{class, code};
use gx_state::zone::{self, ZoneKind};
use gx_view::chars::kw;
use gx_view::derive::Program;
use std::any::Any;

/// Maximum hand size (CR 402.2).
const MAX_HAND: usize = 7;

group! {
    FollowsEdgesF;
    /// A seat's draw that would take its hand over seven cards returns to
    /// the library: the maximum applies at once, not at cleanup (CR 402.2
    /// broken on the "may have any number of cards" edge).
    HandCappedAtSevenOnDraw,
    /// A card with flash is listed as castable only while the stack is empty,
    /// not in response to a spell (CR 304.5 broken on the "only needs
    /// priority" edge).
    FlashListedOnlyOnEmptyStack,
    /// Every attacker of a combat is declared against the first opponent, so
    /// "whenever you attack a player" sees one player attacked (CR 508.3e
    /// broken on the "each second player" edge).
    AttackersMergedIntoFirstOpponent,
}

/// No rule-wide rows: each edge mutant is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped edge mutants: CR ids and the scenario stems each kills on an
/// `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::HandCappedAtSevenOnDraw,
        &["402.2"],
        &["a-real-hand-may-grow-past-seven-until-cleanup"],
    ),
    (
        M::FlashListedOnlyOnEmptyStack,
        &["304.5"],
        &["a-real-flash-creature-is-cast-with-a-spell-on-the-stack"],
    ),
    (
        M::AttackersMergedIntoFirstOpponent,
        &["508.3e"],
        &["an-attack-trigger-fires-once-for-each-player-attacked"],
    ),
];

/// The module each edge mutant breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    (M::HandCappedAtSevenOnDraw, "gx-core::control::step"),
    (M::FlashListedOnlyOnEmptyStack, "gx-core::control::cast::castable"),
    (M::AttackersMergedIntoFirstOpponent, "gx-core::control::combat"),
];

/// Snapshot and hook plan (`HookPlan::of`): `Before.slots` and `Before.turns`
/// plus `Hooks::after`.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl<G: Layout> Game<G> {
    /// Whether `want` casts a flash card out of a hand.
    fn flash_cast(&mut self, want: u32) -> bool {
        let n = self.n();
        let hand: Vec<(usize, u16, u8)> = self
            .g
            .regions()
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| zone::kind(s.zone, n) == ZoneKind::Hand)
            .map(|(i, s)| (i, s.card, s.face))
            .collect();
        hand.into_iter().any(|(i, card, face)| {
            want == code(class::CAST, operand(i as u16, 0, 0))
                && self.prog.face(card, face).keywords & kw::FLASH != 0
        })
    }
}

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self != M::HandCappedAtSevenOnDraw || !g.drew_now(b) {
            return Ok(());
        }
        let a = usize::from(g.g.regions().turn_plan.active);
        let r = g.g.regions();
        let held = zone::segment(r.order, r.zones, r.index, zone::hand(a)).len();
        if held > MAX_HAND {
            g.undraw()?;
        }
        Ok(())
    }

    fn attack<G: Layout>(self, g: &Game<G>, seat: u8, slot: u16, t: u32) -> (u16, u32) {
        if self == M::AttackersMergedIntoFirstOpponent && t < cb::TARGET_OBJ {
            let first = (0..g.seats).find(|&s| s != seat).map_or(t, u32::from);
            return (slot, first);
        }
        (slot, t)
    }

    fn listed<G: Layout>(self, g: &mut Game<G>, want: u32, found: bool) -> bool {
        found && !(self == M::FlashListedOnlyOnEmptyStack && g.stack_len() > 0 && g.flash_cast(want))
    }
}
