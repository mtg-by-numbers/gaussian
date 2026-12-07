//! `gx-scenario::run::engine::mutant::m1_t3`: the wrong engines of the
//! M1T-3 lane ("this ability costs {N} less to activate if an opponent
//! controls K or more ...", CR 601.2f, 118.7), both engine points in
//! `gx-core::control::activate::costs::reduce`.

use super::hooks::Hooks;

group! {
    M1T3;
    /// `reduce::opponent_controls` never tests the opponents: the reduction
    /// applies whatever they control (CR 601.2f).
    ReduceIfIgnored,
    /// `reduce::opponent_controls` counts the opponents' permanents together,
    /// not each opponent alone: three opponents with one each are enough
    /// for "an opponent controls two or more" (CR 601.2f).
    ReduceIfPooled,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ReduceIfIgnored, "reduce-if-ignored"),
    (M::ReduceIfPooled, "reduce-if-pooled"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ReduceIfIgnored,
        &["601.2f"],
        &[
            "an-activation-costs-less-if-one-opponent-controls-two-artifacts",
            "a-graveyard-ability-costs-less-if-an-opponent-controls-four-nonbasic-lands",
        ],
    ),
    (
        M::ReduceIfPooled,
        &["601.2f"],
        &[
            "an-activation-costs-less-if-one-opponent-controls-two-artifacts",
            "a-graveyard-ability-costs-less-if-an-opponent-controls-four-nonbasic-lands",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::ReduceIfIgnored,
        "gx-core::control::activate::costs::reduce",
    ),
    (
        M::ReduceIfPooled,
        "gx-core::control::activate::costs::reduce",
    ),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
