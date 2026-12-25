//! `gx-scenario::run::engine::mutant::eng_addl`: engine points for a required
//! additional cost with a discard or a sacrifice (CR 601.2b, 601.2h, 118.8,
//! 118.3), and for an activation's sacrifice or counters leg beside the mana
//! that would take its permanents (CR 602.2b). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only. To add one: a variant, a `POINTS` row, a `SCOPED` row, a
//! `HOMES` row and the `on(..)` call site.

group! {
    EngAddl;
    /// Stage `COSTS` pays the first candidate for a required additional
    /// discard or sacrifice, not the one its caster chose (CR 601.2b, 601.2h).
    AdditionalCostWrongCard,
    /// The listing offers a spell whose required additional cost nothing can
    /// pay (CR 601.2b, 118.3).
    AdditionalCostUnchecked,
    /// Alternate-origin and permission cast listing omits the required
    /// additional cost check (CR 601.2b, 118.8, 118.9d).
    OriginAdditionalCostUnchecked,
    /// After the mana is paid, the cast commits without paying its required
    /// additional sacrifice (CR 601.2g, 601.2h).
    CostLegSkippedAfterMana,
    /// A tap part of the cost (an alternative, conspire, an additional cost)
    /// is paid before mana abilities may be used (CR 601.2g, 601.2h).
    TapCostBeforeMana,
    /// An activation whose mana is already in the pool is paid with no chance
    /// to use mana abilities (CR 602.2b, 601.2g).
    PoolSkipsActivationWindow,
    /// An activation whose cost is `{0}`, printed or reduced to it, is paid with no
    /// chance to use mana abilities (CR 118.5, 602.2b, 601.2g).
    ZeroCostSkipsActivationWindow,
    /// An activation that pays `{0}` beside another part of its cost asks for no mana ability
    /// (wrong, CR 118.5, 601.2g, 602.2b).
    ZeroManaBesidePartsSkipsWindow,
    /// A cast that pays no mana asks for mana abilities (CR 601.2g).
    WindowWithNoManaInTheCost,
    /// The listing counts a creature a required additional sacrifice needs
    /// as mana too, when its mana ability sacrifices it (CR 601.2h, 118.3).
    CastSacrificeLegUnreserved,
    /// The mana beside a required sacrifice is one walk's: a creature that
    /// makes mana of no use here is no helper for another source's tap cost
    /// (CR 601.2g, 605.3a).
    CastCostLegAsksOneWalk,
    /// The walks after the first forget the sacrifice, and take its creature
    /// for mana (CR 601.2h, 118.10).
    CastCostLegAgainUnkept,
    /// The same for the sacrifice of a cost choice (CR 601.2h, 118.10).
    CostChoiceSacrificeUnreserved,
    /// The listing refuses a cost choice whose sacrifice leaves too little
    /// mana, though its mana way can be paid (CR 601.2b).
    CostChoiceSacrificeWayOnly,
    /// The activation listing counts a permanent its sacrifice or counters
    /// leg needs as mana too, when a mana ability would sacrifice it
    /// (CR 602.2b, 601.2h, 118.3).
    ActCostLegUnreserved,
    /// The same for a sacrifice whose power, toughness or mana value the ability's effect reads
    /// alone (CR 602.2b, 601.2h, 118.3).
    ActReadSacrificeUnreserved,
    /// More permanents than the cost has mana symbols are enough for its sacrifice, though a mana
    /// ability that costs mana takes one more (CR 602.2b, 601.2h, 118.3).
    ActKeptCountPastFedMana,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AdditionalCostWrongCard, "additional-cost-wrong-card"),
    (M::AdditionalCostUnchecked, "additional-cost-unchecked"),
    (
        M::OriginAdditionalCostUnchecked,
        "origin-additional-cost-unchecked",
    ),
    (M::CostLegSkippedAfterMana, "cost-leg-skipped-after-mana"),
    (M::TapCostBeforeMana, "tap-cost-before-mana"),
    (
        M::PoolSkipsActivationWindow,
        "pool-skips-activation-window",
    ),
    (
        M::ZeroCostSkipsActivationWindow,
        "zero-cost-skips-activation-window",
    ),
    (
        M::ZeroManaBesidePartsSkipsWindow,
        "zero-mana-beside-parts-skips-window",
    ),
    (
        M::WindowWithNoManaInTheCost,
        "window-with-no-mana-in-the-cost",
    ),
    (
        M::CastSacrificeLegUnreserved,
        "cast-sacrifice-leg-unreserved",
    ),
    (M::CastCostLegAsksOneWalk, "cast-cost-leg-asks-one-walk"),
    (M::CastCostLegAgainUnkept, "cast-cost-leg-again-unkept"),
    (
        M::CostChoiceSacrificeUnreserved,
        "cost-choice-sacrifice-unreserved",
    ),
    (
        M::CostChoiceSacrificeWayOnly,
        "cost-choice-sacrifice-way-only",
    ),
    (M::ActCostLegUnreserved, "act-cost-leg-unreserved"),
    (
        M::ActReadSacrificeUnreserved,
        "act-read-sacrifice-unreserved",
    ),
    (M::ActKeptCountPastFedMana, "act-kept-count-past-fed-mana"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AdditionalCostWrongCard,
        &["601.2", "701.9a"],
        &["a-required-discard-cost-is-paid-as-the-spell-is-cast"],
    ),
    (
        M::AdditionalCostUnchecked,
        &["601.2", "601.2h", "118.3"],
        &["a-spell-with-nothing-to-discard-is-not-castable"],
    ),
    (
        M::OriginAdditionalCostUnchecked,
        &["601.2h", "702.34a"],
        &["an-origin-cast-checks-required-additional-costs"],
    ),
    (
        M::CostLegSkippedAfterMana,
        &["601.2g"],
        &["a-land-tapped-for-mana-is-then-sacrificed-as-a-cost"],
    ),
    (
        M::TapCostBeforeMana,
        &["601.2g"],
        &[
            "a-conspired-spell-taps-its-creatures-after-the-mana-abilities",
            "a-tapped-cost-leaves-the-mana-payable",
            "two-tapped-costs-leave-the-mana-payable",
            "three-tapped-costs-leave-the-mana-payable",
        ],
    ),
    (
        M::PoolSkipsActivationWindow,
        &["602.2b", "601.2g"],
        &["mana-abilities-may-be-used-while-the-pool-pays-an-activation"],
    ),
    (
        M::ZeroCostSkipsActivationWindow,
        &["602.2b", "601.2g"],
        &[
            "mana-abilities-may-be-used-while-paying-an-activation-of-zero",
            "mana-abilities-may-be-used-while-paying-an-activation-reduced-to-zero",
        ],
    ),
    (
        M::ZeroManaBesidePartsSkipsWindow,
        &["602.2b", "601.2g"],
        &[
            "mana-abilities-may-be-used-while-paying-zero-beside-an-exiled-card",
            "mana-abilities-may-be-used-while-paying-a-mana-cost-of-zero-for-an-ability",
        ],
    ),
    (
        M::WindowWithNoManaInTheCost,
        &["601.2g"],
        &["a-cast-that-pays-no-mana-asks-for-no-mana-ability"],
    ),
    (
        M::CastSacrificeLegUnreserved,
        &["601.2h", "118.3"],
        &["a-sacrificed-creature-is-not-also-its-mana"],
    ),
    (
        M::CastCostLegAsksOneWalk,
        &["601.2h"],
        &[
            "a-creature-tapped-for-another-source-is-then-the-required-sacrifice",
            "a-land-tapped-for-another-source-is-then-the-required-sacrifice",
        ],
    ),
    (
        M::CastCostLegAgainUnkept,
        &["601.2h"],
        &["a-required-sacrifice-is-not-also-the-mana-beside-a-source-that-taps-it"],
    ),
    (
        M::CostChoiceSacrificeUnreserved,
        &["601.2h"],
        &[
            "a-creature-that-is-its-own-mana-is-not-also-the-chosen-sacrifice",
            "a-creature-another-source-sacrifices-is-not-also-the-chosen-sacrifice",
        ],
    ),
    (
        M::CostChoiceSacrificeWayOnly,
        &["601.2h"],
        &["a-choice-of-costs-is-castable-when-the-creature-s-own-mana-pays-the-other-way"],
    ),
    (
        M::ActCostLegUnreserved,
        &["602.2b", "118.3"],
        &["an-ability-sacrificing-a-creature-does-not-also-count-it-as-mana"],
    ),
    (
        M::ActReadSacrificeUnreserved,
        &["602.2b", "118.3"],
        &[
            "a-real-creature-given-up-for-mana-is-not-also-the-sacrifice-whose-toughness-is-read",
            "a-real-creature-given-up-for-mana-is-not-also-the-other-creature-whose-power-is-read",
        ],
    ),
    (
        M::ActKeptCountPastFedMana,
        &["602.2b", "118.3"],
        &["a-creature-given-up-to-feed-another-for-mana-is-not-also-the-sacrifice"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AdditionalCostWrongCard, "gx-core::control::cast::required_cost"),
    (M::AdditionalCostUnchecked, "gx-core::control::cast::required_cost"),
    (
        M::OriginAdditionalCostUnchecked,
        "gx-core::control::cast::origin",
    ),
    (M::CostLegSkippedAfterMana, "gx-core::control::cast::costs"),
    (M::TapCostBeforeMana, "gx-core::control::cast::total"),
    (
        M::PoolSkipsActivationWindow,
        "gx-core::control::activate::stages",
    ),
    (
        M::ZeroCostSkipsActivationWindow,
        "gx-core::control::activate::stages",
    ),
    (
        M::ZeroManaBesidePartsSkipsWindow,
        "gx-core::control::activate::stages",
    ),
    (
        M::WindowWithNoManaInTheCost,
        "gx-core::control::cast::total",
    ),
    (
        M::CastSacrificeLegUnreserved,
        "gx-core::control::cast::required_cost",
    ),
    (
        M::CastCostLegAsksOneWalk,
        "gx-core::control::cast::required_cost",
    ),
    (
        M::CastCostLegAgainUnkept,
        "gx-core::control::cast::required_cost",
    ),
    (
        M::CostChoiceSacrificeUnreserved,
        "gx-core::control::cast::required_cost",
    ),
    (
        M::CostChoiceSacrificeWayOnly,
        "gx-core::control::cast::required_cost",
    ),
    (
        M::ActCostLegUnreserved,
        "gx-core::control::activate::afford",
    ),
    (
        M::ActReadSacrificeUnreserved,
        "gx-core::control::activate::costs",
    ),
    (
        M::ActKeptCountPastFedMana,
        "gx-core::control::activate::afford",
    ),
];
