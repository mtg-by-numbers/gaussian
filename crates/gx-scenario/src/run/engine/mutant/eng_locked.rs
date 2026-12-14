//! `gx-scenario::run::engine::mutant::eng_locked`: engine points for the
//! locked sets of an effect that lasts for a duration (CR 611.2c). A variant
//! is a one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build
//! only. To add one: a variant, a `POINTS` row, a `SCOPED` row, a `HOMES` row
//! and the `on(..)` call site.

group! {
    EngLocked;
    /// With every locked set held, the cold reclaim of a set that has emptied
    /// finds none, so the next effect that fixes a set is not made
    /// (CR 611.2c).
    EmptiedLockedSetNotReclaimed,
    /// With every locked set held and none empty, the sum of the records that
    /// only add to power and toughness gives each binary digit of a member's
    /// count the weight one, so pumps are lost (CR 611.2c).
    LockedSetSumUnweighted,
    /// With every locked set held and none empty, a record whose set has one
    /// member is written again scoped to that object; here it is ended and
    /// not written again, so the effect is lost (CR 611.2c).
    LockedSingleMemberForgotten,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::EmptiedLockedSetNotReclaimed,
        "emptied-locked-set-not-reclaimed",
    ),
    (M::LockedSetSumUnweighted, "locked-set-sum-unweighted"),
    (
        M::LockedSingleMemberForgotten,
        "locked-single-member-forgotten",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EmptiedLockedSetNotReclaimed,
        &["611.2c"],
        &["an-emptied-locked-set-is-reused-when-all-sets-are-held"],
    ),
    (
        M::LockedSetSumUnweighted,
        &["611.2c"],
        &["more-growing-pumps-in-a-turn-than-locked-sets-all-count"],
    ),
    (
        M::LockedSingleMemberForgotten,
        &["611.2c"],
        &["more-keyword-grants-in-a-turn-than-locked-sets-all-apply"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EmptiedLockedSetNotReclaimed, "gx-core::exec::effect"),
    (M::LockedSetSumUnweighted, "gx-core::exec::effect"),
    (M::LockedSingleMemberForgotten, "gx-core::exec::effect"),
];
