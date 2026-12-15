// group: LastCounter + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::last_counter`: the wrong engine of a
//! trigger on the removal of the last counter of a kind (CR 603.2, 122.1,
//! 702.63a, #4969). The engine point is one in `gx-core` behind
//! `gx_state::mutant::on("name")` (`POINTS`). Compiled in a debug build only.

group! {
    LastCounter;
    /// The row fires for every removal of a time counter, not only the one
    /// that leaves none (wrong, CR 702.63a). Engine point
    /// `last-counter-fires-each-removal` in `gx-core::trigger::last_removed`.
    LastCounterFiresEachRemoval,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::LastCounterFiresEachRemoval,
    "last-counter-fires-each-removal",
)];

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::LastCounterFiresEachRemoval,
    &["702.63a"],
    &["a-real-vanishing-creature-loses-a-counter-each-upkeep-and-is-sacrificed-at-the-last"],
)];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::LastCounterFiresEachRemoval,
    "gx-core::trigger::last_removed",
)];
