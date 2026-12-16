// group: PerTarget + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::per_target`: wrong engines of a per-target
//! additional cost (CR 601.2c, 601.2f, 118.9d; `gx_core::control::cast::per_target`).

group! {
    PerTarget;
    /// First target pays the per-target increase too (CR 601.2c, 601.2f).
    TargetsBeyondCountsFirst,
    /// Increase applies at most once whatever the target count (CR 601.2c, 601.2f).
    TargetsBeyondOnce,
    /// Extra targets stay offered past payable mana (CR 601.2c, 601.2h).
    TargetsBeyondUncapped,
    /// Free cast skips the per-target additional cost (CR 118.9d, 601.2f).
    FreeCastSkipsTargetsBeyond,
}

pub const POINTS: &[(M, &str)] = &[
    (M::TargetsBeyondCountsFirst, "targets-beyond-counts-first"),
    (M::TargetsBeyondOnce, "targets-beyond-once"),
    (M::TargetsBeyondUncapped, "targets-beyond-uncapped"),
    (M::FreeCastSkipsTargetsBeyond, "targets-beyond-free-skips"),
];

pub const ALL: &[(M, &[&str])] = &[];

pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TargetsBeyondCountsFirst, &["601.2f"], &["a-real-per-target-spell-pays-only-its-printed-cost-for-one-target"]),
    (M::TargetsBeyondOnce, &["601.2f"], &["a-real-per-target-spell-pays-two-increases-for-three-targets"]),
    (M::TargetsBeyondUncapped, &["601.2c"], &["a-real-per-target-spell-caps-targets-at-payable-mana"]),
    (M::FreeCastSkipsTargetsBeyond, &["601.2f"], &["a-real-per-target-spell-cast-free-still-pays-extra-targets"]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::TargetsBeyondCountsFirst, "gx-core::control::cast::per_target"),
    (M::TargetsBeyondOnce, "gx-core::control::cast::per_target"),
    (M::TargetsBeyondUncapped, "gx-core::control::cast::per_target"),
    (M::FreeCastSkipsTargetsBeyond, "gx-core::control::cast::per_target"),
];
