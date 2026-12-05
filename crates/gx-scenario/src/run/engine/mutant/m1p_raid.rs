//! `gx-scenario::run::engine::mutant::m1p_raid`: the wrong engines of the
//! M1P-5b lane (raid, "if you attacked this turn"). An engine point is a
//! one-line wrong branch in `gx-state` or `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on
//! for each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled
//! in a debug build only. The lane's wrong compiles are in `cr_compile_c`.

use super::hooks::Hooks;

group! {
    M1pRaid;
    /// A creature put onto the battlefield attacking marks its seat as having
    /// attacked this turn, so "if you attacked this turn" holds after an
    /// effect alone (wrong, CR 508.4). Engine point
    /// `attacked-seats-count-entered` in `gx-state`'s `DeclareAttacker` fold.
    AttackedSeatsCountEntered,
    /// "If you attacked this turn" holds when any seat attacked this turn,
    /// not only its controller (wrong, CR 508.1, 608.2h). Engine point
    /// `attacked-this-turn-any-seat` in `gx-core::trigger::cond`.
    AttackedThisTurnAnySeat,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AttackedSeatsCountEntered, "attacked-seats-count-entered"),
    (M::AttackedThisTurnAnySeat, "attacked-this-turn-any-seat"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AttackedSeatsCountEntered,
        &["508.4"],
        &["a-creature-put-onto-the-attack-is-no-attack-this-turn"],
    ),
    (
        M::AttackedThisTurnAnySeat,
        &["608.2h"],
        &["another-seats-attack-is-not-an-attack-of-yours"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::AttackedSeatsCountEntered,
        "gx-state::event::emit::combat",
    ),
    (M::AttackedThisTurnAnySeat, "gx-core::trigger::cond"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
