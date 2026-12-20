// group: EngRestrictedCost + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_restricted_cost`: the engine points
//! for units restricted to abilities of artifact sources, and units with a
//! rider, paying the cost of an artifact's mana ability, in the payment window
//! and in the listing's search (CR 106.6, 605.1a, 601.2g, 605.3a; #6402). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngRestrictedCost;
    /// The window lets only the subtype classes a source admits pay its mana
    /// ability's cost, so a unit for abilities of artifact sources does not
    /// pay an artifact's mana ability while paying, and a cast the listing
    /// counts does not complete (wrong, CR 106.6, 605.1a).
    OwnCostCardTypeClassesDropped,
    /// The listing's search pays a coupled cost with one unit of a source of
    /// several alternatives and loses the rest of that alternative, so two
    /// units for abilities of artifacts from one `{T}` pay only one of an
    /// artifact's `{2}` and the cast is not listed (wrong, CR 605.3a, 106.6).
    CoupledCostAltRestLost,
    /// The listing's search refuses a unit with a rider (class 128 and up) as
    /// the payment of a mana ability's cost, so a pair whose rider only grants
    /// haste pays no artifact's `{1}` and the cast is not listed (wrong, CR
    /// 106.6: a rider is no restriction on spending).
    CoupledCostRefusesRiderMana,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::OwnCostCardTypeClassesDropped,
        "own-cost-card-type-classes-dropped",
    ),
    (M::CoupledCostAltRestLost, "coupled-cost-alt-rest-lost"),
    (
        M::CoupledCostRefusesRiderMana,
        "coupled-cost-refuses-rider-mana",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OwnCostCardTypeClassesDropped,
        &["106.6", "601.2g"],
        &["mana-for-artifact-abilities-pays-an-artifacts-mana-ability-while-paying"],
    ),
    (
        M::CoupledCostAltRestLost,
        &["106.6", "605.3a"],
        &["both-units-of-a-restricted-pair-pay-an-artifacts-mana-ability-cost"],
    ),
    (
        M::CoupledCostRefusesRiderMana,
        &["106.6", "605.3a"],
        &["mana-with-a-haste-rider-pays-an-artifacts-mana-ability-cost"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::OwnCostCardTypeClassesDropped,
        "gx-core::control::activate::potential::coupled::classes",
    ),
    (M::CoupledCostAltRestLost, "gx-core::mana::coupled::take"),
    (M::CoupledCostRefusesRiderMana, "gx-core::mana::coupled::cost"),
];
