// group: CostTargets + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cost_targets`: engine points for a cost
//! modifier of "spells that target <objects>" (CR 115.1, 601.2c, 601.2f). A variant
//! is a one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    CostTargets;
    /// A targeting cost modifier counts every object target of the spell, not
    /// only those that pass its filter (wrong, CR 601.2f, 113.10).
    CostTargetsFilterIgnored,
    /// A targeting cost modifier applies once however many of the spell's
    /// distinct targets pass it (wrong, CR 113.10, 118.7).
    CostTargetsCountedOnce,
    /// The cost a target adds is not looked at when it is offered, nor when a spell
    /// that can target nothing else is listed (wrong, CR 601.2c, 601.2f, 601.2h; #7013).
    TargetTaxUnread,
    /// A target whose added cost the engine cannot tell is payable is left out
    /// (wrong, CR 601.2c, 601.2g, 601.2h; #7013).
    TargetTaxInDoubtHides,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CostTargetsFilterIgnored, "cost-targets-filter-ignored"),
    (M::CostTargetsCountedOnce, "cost-targets-counted-once"),
    (M::TargetTaxUnread, "target-tax-unread"),
    (M::TargetTaxInDoubtHides, "target-tax-in-doubt-hides"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CostTargetsFilterIgnored,
        &["601.2f"],
        &["a-real-spell-an-opponent-casts-at-a-flying-creature-costs-two-more"],
    ),
    (
        M::CostTargetsCountedOnce,
        &["601.2f"],
        &["a-real-spell-at-two-flying-creatures-costs-two-more-for-each"],
    ),
    (
        M::TargetTaxUnread,
        &["601.2f"],
        &[
            "a-real-target-whose-added-cost-cannot-be-paid-is-not-offered",
            "a-real-spell-whose-only-target-adds-a-cost-that-cannot-be-paid-is-not-castable",
            "a-real-spell-whose-second-target-adds-a-cost-that-cannot-be-paid-is-not-castable",
            "a-real-target-whose-added-cost-is-past-convoke-is-not-offered",
            "an-up-to-target-whose-added-cost-cannot-be-paid-is-left-unchosen",
            "a-real-second-target-is-not-offered-once-the-first-took-the-mana-for-its-cost",
        ],
    ),
    (
        M::TargetTaxInDoubtHides,
        &["601.2f"],
        &["a-real-target-whose-added-cost-a-tapped-for-mana-trigger-pays-is-offered"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CostTargetsFilterIgnored, "gx-core::control::cast::costmods"),
    (M::CostTargetsCountedOnce, "gx-core::control::cast::costmods"),
    (M::TargetTaxUnread, "gx-core::control::cast::costmods"),
    (M::TargetTaxInDoubtHides, "gx-core::control::cast::costmods"),
];
