// group: EngColourChoiceCost + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_colour_choice_cost`: the engine
//! points for a colour choice of several units (two or three mana of any one
//! colour) paying the cost of a mana ability in the listing's search, and the
//! units of the colour chosen it keeps (CR 106.1, 106.4, 106.6, 605.3a; #6454).
//! A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngColourChoiceCost;
    /// The listing's search refuses every unit of a colour choice of several
    /// units as the payment of a mana ability's cost, so such a source pays no
    /// filter's `{1}` and the cast is not listed (wrong, CR 106.1, 605.3a).
    CoupledCostRefusesColourChoice,
    /// The listing's search pays a mana ability's cost with one unit of a
    /// colour choice and loses the others of the colour chosen, so a source of
    /// three of one colour leaves nothing for the spell's generic part (wrong,
    /// CR 106.1, 106.4: the rest stays in the pool).
    CoupledCostColourChoiceRestLost,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::CoupledCostRefusesColourChoice,
        "coupled-cost-refuses-colour-choice",
    ),
    (
        M::CoupledCostColourChoiceRestLost,
        "coupled-cost-colour-choice-rest-lost",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CoupledCostRefusesColourChoice,
        &["605.3a", "601.2g"],
        &[
            "a-colour-choice-for-artifacts-pays-an-artifacts-mana-ability-cost",
            "the-rest-of-a-colour-choice-pays-after-one-unit-pays-a-signet",
        ],
    ),
    (
        M::CoupledCostColourChoiceRestLost,
        &["605.3a", "601.2g"],
        &["the-rest-of-a-colour-choice-pays-after-one-unit-pays-a-signet"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::CoupledCostRefusesColourChoice,
        "gx-core::mana::coupled::take",
    ),
    (
        M::CoupledCostColourChoiceRestLost,
        "gx-core::mana::coupled::take",
    ),
];
