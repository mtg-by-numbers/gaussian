// group: TargetCount + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::target_count`: the wrong engines of a
//! target word whose number the announced X bounds (CR 601.2c, 107.3a;
//! `gx_core::control::cast::count`).

group! {
    TargetCount;
    /// An "X target" word is not capped at X (CR 601.2c).
    TargetCountIgnoresMax,
    /// An "X target" word may end below X: `DONE` is offered early (CR 601.2c).
    TargetCountDoneEarly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TargetCountIgnoresMax, "target-count-ignores-max"),
    (M::TargetCountDoneEarly, "target-count-done-early"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TargetCountIgnoresMax,
        &["601.2c"],
        &["a-real-x-target-word-takes-exactly-x-targets"],
    ),
    (
        M::TargetCountDoneEarly,
        &["601.2c"],
        &["a-real-x-target-word-takes-exactly-x-targets"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TargetCountIgnoresMax, "gx-core::control::cast::count"),
    (M::TargetCountDoneEarly, "gx-core::control::cast::count"),
];
