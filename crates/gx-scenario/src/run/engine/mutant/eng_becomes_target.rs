//! `gx-scenario::run::engine::mutant::eng_becomes_target`: the engine points for
//! "whenever a permanent becomes the target of a spell or ability" (CR 603.2,
//! 603.2c). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngBecomesTarget;
    /// A becomes-a-target row hears a spell or ability of any controller: the
    /// row's seat relation is not tested (CR 603.2).
    BecomesTargetSeatIgnored,
    /// Only the first object a spell or ability targets is heard, not each
    /// (CR 603.2).
    BecomesTargetFirstOnly,
    /// Of a spell or ability with more than 32 targets only the first 32 are heard (CR 601.2c).
    BecomesTargetHearsThirtyTwo,
    /// A becomes-a-target row hears an object in any zone, not only a
    /// permanent on the battlefield (CR 109.2, 603.2).
    TargetHeardInAnyZone,
    /// The targets of a spell or activated ability are heard once every cost is paid, so what a cost took
    /// away hears nothing (CR 601.2c, 602.2b, 603.2, 702.21a).
    TargetsAskedAfterCosts,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::BecomesTargetSeatIgnored, "becomes-target-seat-ignored"),
    (M::BecomesTargetFirstOnly, "becomes-target-first-only"),
    (M::BecomesTargetHearsThirtyTwo, "becomes-target-hears-thirty-two"),
    (M::TargetHeardInAnyZone, "becomes-target-any-zone"),
    (M::TargetsAskedAfterCosts, "becomes-target-after-the-costs"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BecomesTargetSeatIgnored,
        &["603.2"],
        &["a-permanent-that-becomes-a-target-triggers-its-watcher"],
    ),
    (
        M::BecomesTargetFirstOnly,
        &["603.2"],
        &["a-permanent-that-becomes-a-target-triggers-its-watcher"],
    ),
    (
        M::BecomesTargetHearsThirtyTwo,
        &["601.2c"],
        &["a-watcher-triggers-for-each-of-thirty-four-creatures-that-become-targets-of-one-spell"],
    ),
    (
        M::TargetHeardInAnyZone,
        &["603.2"],
        &["a-card-in-a-graveyard-does-not-trigger-a-becomes-target-watcher"],
    ),
    (
        M::TargetsAskedAfterCosts,
        &["601.2c"],
        &[
            "a-creature-does-not-hear-a-target-chosen-before-a-cost-gives-it-the-trigger",
            "a-threshold-creature-hears-the-spell-whose-delve-empties-the-graveyard",
            "an-aura-that-gives-a-becomes-target-trigger-is-sacrificed-for-the-spell-that-targets-its-host",
            "a-permanent-that-watches-every-target-is-sacrificed-for-the-spell-it-hears",
            "an-aura-is-sacrificed-for-the-spell-that-targets-its-host",
            "an-enchantment-that-gives-a-becomes-target-trigger-is-sacrificed-for-the-spell",
            "a-watcher-is-sacrificed-for-the-spell-whose-target-it-hears",
            "a-creature-is-sacrificed-for-the-spell-that-targets-it",
            "an-aura-that-destroys-a-targeted-host-is-sacrificed-for-the-spell",
        ],
    ),
    (
        M::TargetsAskedAfterCosts,
        &["602.2b"],
        &[
            "a-watcher-of-its-type-is-sacrificed-for-the-ability-it-hears",
            "a-watcher-is-sacrificed-for-the-ability-whose-target-it-hears",
            "a-creature-is-sacrificed-for-the-ability-that-targets-it",
            "a-creature-whose-land-tax-hears-a-target-is-sacrificed-for-the-ability",
            "a-creature-that-burns-who-targets-it-is-sacrificed-for-the-ability",
            "a-watcher-that-marks-its-targets-is-sacrificed-for-the-ability",
            "a-creature-that-costs-life-as-a-target-is-sacrificed-for-the-ability",
        ],
    ),
    (
        M::TargetsAskedAfterCosts,
        &["601.2c"],
        &[
            "an-aura-that-gives-ward-is-sacrificed-for-the-spell-that-targets-its-host",
            "an-equipment-that-gives-ward-is-sacrificed-for-the-spell-that-targets-its-host",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BecomesTargetSeatIgnored, "gx-core::trigger::program"),
    (M::BecomesTargetFirstOnly, "gx-core::trigger::becomes_target"),
    (M::BecomesTargetHearsThirtyTwo, "gx-core::trigger::becomes_target"),
    (M::TargetHeardInAnyZone, "gx-core::trigger::program"),
    (M::TargetsAskedAfterCosts, "gx-core::trigger::becomes_target"),
];
