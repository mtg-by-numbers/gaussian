//! `gx-scenario::run::engine::mutant::m1_t15`: the wrong engines of the
//! M1T-15 lane (choosing objects during resolution, CR 608.2d), here the
//! put-from-hand shape (`CHOOSE_HAND` then `PUT_ONTO_BATTLEFIELD`).
//!
//! - `PutFromHandTappedIgnored`: a card put from a hand enters untapped
//!   whatever the instruction says, because the wrong engine reads no flag
//!   (CR 614.1d).
//!
//! - `SacrificeAnyTakesAll`: a sacrifice of "any number" takes every
//!   permanent it offers, because the wrong engine never asks the controller
//!   (CR 701.21a, 608.2d).
//! - `AttachedLkiReadsCurrentOnly`: the object an Aura was attached to is
//!   forgotten when the Aura leaves, so a trigger that outlives it reads no
//!   host (CR 608.2h).
//!
//! The first and the put-from-hand mutant are program text (the lane needs
//! no snapshot): they rewrite a routine's text only. The last breaks the
//! store after each action: it drops the attached object of every held
//! last-known row.

use super::Before;
use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::zone;
use std::any::Any;

group! {
    M1T15;
    /// A card put from a hand enters untapped whatever the instruction
    /// says: the wrong engine reads no `PUT_ONTO_BATTLEFIELD` flag
    /// (CR 614.1d).
    PutFromHandTappedIgnored,
    /// A sacrifice of any number takes every permanent it offers: the wrong
    /// engine never asks the controller which (CR 701.21a, 608.2d).
    SacrificeAnyTakesAll,
    /// A held last-known row forgets the object its Aura was attached to, so
    /// a trigger that outlives the Aura reads no host (CR 608.2h).
    AttachedLkiReadsCurrentOnly,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PutFromHandTappedIgnored,
        &["614.1d"],
        &["a-card-put-from-a-hand-onto-the-battlefield-enters-tapped"],
    ),
    (
        M::SacrificeAnyTakesAll,
        &["701.21a"],
        &["sacrifice-any-number-then-draw-that-many"],
    ),
    (
        M::AttachedLkiReadsCurrentOnly,
        &["608.2h"],
        &[
            "tap-the-enchanted-creature-after-the-aura-left",
            "an-aura-sacrificed-to-its-own-ability-pumps-the-creature-it-was-on",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(M::AttachedLkiReadsCurrentOnly, "gx-core::exec")];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the mutation rewrites the routine's text before it is
/// assembled, so no earlier store is saved and no store hook runs.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

impl Hooks for M {
    fn text(self, t: &str) -> Option<String> {
        match self {
            M::PutFromHandTappedIgnored if t.contains("CHOOSE_HAND") => {
                // The tapped flag of the put-from-hand loop: `#1` enters
                // tapped, `#0` untapped (CR 614.1d).
                Some(t.replace(
                    "PUT_ONTO_BATTLEFIELD r1, ctx.controller, #1",
                    "PUT_ONTO_BATTLEFIELD r1, ctx.controller, #0",
                ))
            }
            // The question of the any-number loop (`CHOOSE_MAY` over each
            // permanent) answers yes without asking (CR 701.21a, 608.2d).
            M::SacrificeAnyTakesAll if t.contains("SET_ADD") && t.contains("CHOOSE_MAY") => {
                Some(t.replace("CHOOSE_MAY r1, ctx.controller", "LOAD r1, #1"))
            }
            _ => None,
        }
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self == M::AttachedLkiReadsCurrentOnly {
            let r = g.g.regions();
            for (i, row) in r.lki.iter_mut().enumerate() {
                if !zone::bit(r.lki_free, i) {
                    row.attached = 0;
                }
            }
        }
        Ok(())
    }
}
