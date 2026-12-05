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
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::EmptiedLockedSetNotReclaimed,
    "emptied-locked-set-not-reclaimed",
)];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::EmptiedLockedSetNotReclaimed,
    &["611.2c"],
    &["an-emptied-locked-set-is-reused-when-all-sets-are-held"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::EmptiedLockedSetNotReclaimed, "gx-core::exec::effect")];
