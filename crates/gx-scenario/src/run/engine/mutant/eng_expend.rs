// group: EngExpend + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_expend`: the engine points for
//! expending (CR 700.14). A variant is a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    EngExpend;
    /// Mana an ability costs counts as mana spent on spells (CR 700.14).
    ExpendCountsAbilities,
    /// A threshold already passed this turn is heard again by each later
    /// payment (CR 700.14).
    ExpendRepeats,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ExpendCountsAbilities, "expend-counts-abilities"),
    (M::ExpendRepeats, "expend-repeats"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ExpendCountsAbilities,
        &["700.14"],
        &["spending-mana-on-spells-passes-an-expend-threshold-once"],
    ),
    (
        M::ExpendRepeats,
        &["700.14"],
        &[
            "spending-mana-on-spells-passes-an-expend-threshold-once",
            "a-real-expend-four-watcher-hears-the-total-once",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ExpendCountsAbilities, "gx-core::control::activate::pay"),
    (M::ExpendRepeats, "gx-core::trigger::program::keyword"),
];
