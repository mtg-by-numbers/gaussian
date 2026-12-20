//! `gx-scenario::run::engine::mutant::pb12`: the wrong engines of the partial
//! burndown lane 12 (CR 306.5a, 310.4a, 310.9e, 310.9g).
//! A fixture, never a game.

use super::hooks::Hooks;

group! {
    Pb12;
    /// The program answers a printed loyalty of 0, so a planeswalker off the
    /// battlefield has no loyalty number (CR 306.5a broken).
    PrintedLoyaltyZero,
    /// The program answers a printed defense of 0 (CR 310.4a broken).
    PrintedDefenseZero,
}

/// This group's wrong engines: each one is a claim-scoped guard, so none is
/// rule-wide (a rule-wide row would try the wrong engine on every scenario
/// that cites the id).
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PrintedLoyaltyZero,
        &["306.5a"],
        &["a-planeswalkers-loyalty-off-the-battlefield-is-printed"],
    ),
    (
        M::PrintedDefenseZero,
        &["310.4a"],
        &["a-battles-defense-off-the-battlefield-is-printed"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PrintedLoyaltyZero, "gx-view::chars"),
    (M::PrintedDefenseZero, "gx-view::chars"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): program faults, no snapshot and no hook.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

impl Hooks for M {}
