// group: Cr45OwnB + HOMES + SCOPED + POINTS + PLAN
//! `gx-scenario::run::engine::mutant::cr_4_5_own_b`: a wrong engine of its own
//! for ids of sections 4 and 5 whose only kill belonged to a neighbour id
//! (#4806). Each row names exactly one id. The graveyard break runs in the
//! `after` hook; the others are engine points in `gx-core` behind
//! `gx_state::mutant::on("name")` (debug builds only).

use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::zone::{self, ZoneKind};

group! {
    Cr45OwnB;
    /// A move meets only the replacement effects of the moving object (CR 400.6).
    MoveReplacementsOwnOnly,
    /// A graveyard's cards are known to the owner alone (CR 404.2).
    GraveyardKnownToOwner,
    /// A land play is put on the stack, not onto the battlefield (CR 405.6d).
    LandPlayUsesStack,
    /// A postcombat main phase adds lore counters too (CR 505.4).
    LoreAlsoPostcombat,
    /// A seat that is not the active seat may play a land (CR 505.6b).
    LandPlayAnySeat,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::MoveReplacementsOwnOnly, "zone-move-own-replacements-only"),
    (M::LandPlayUsesStack, "land-play-uses-stack"),
    (M::LoreAlsoPostcombat, "lore-step-also-postcombat"),
    (M::LandPlayAnySeat, "land-play-any-seat"),
];

/// No row is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its one CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::MoveReplacementsOwnOnly, &["400.6"], &["die-replaced-by-exile"]),
    (M::GraveyardKnownToOwner, &["404.2"], &["a-zone-is-public-or-hidden"]),
    (M::LandPlayUsesStack, &["405.6d"], &["a-special-action-does-not-use-the-stack"]),
    (
        M::LoreAlsoPostcombat,
        &["505.4"],
        &["a-saga-gets-one-lore-counter-a-turn-from-the-precombat-main-only"],
    ),
    (M::LandPlayAnySeat, &["505.6b"], &["no-land-in-another-players-turn"]),
];

/// The module each wrong engine breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (M::MoveReplacementsOwnOnly, "gx-core::replace"),
    (M::GraveyardKnownToOwner, "gx-view::seat_view"),
    (M::LandPlayUsesStack, "gx-core::control::land"),
    (M::LoreAlsoPostcombat, "gx-core::control::step::lore"),
    (M::LandPlayAnySeat, "gx-core::legal"),
];

/// The `after` hook reads the slots as they were.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(true, false, false)
}

impl super::hooks::Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        let n = g.n();
        for i in 0..b.slots.len() {
            let Some(now) = g.g.regions().slots.get(i).copied() else {
                continue;
            };
            if self == M::GraveyardKnownToOwner && zone::kind(now.zone, n) == ZoneKind::Graveyard {
                g.write_slot(i, |s| s.known = 1 << s.owner());
            }
        }
        Ok(())
    }
}
