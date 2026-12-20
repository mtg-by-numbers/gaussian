// group: EngRestrictedCost + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_restricted_cost`: the engine point
//! for a unit restricted to abilities of artifact sources paying the cost of an
//! artifact's mana ability in the payment window (CR 106.6, 605.1a, 601.2g;
//! #6402). A variant is a one-line wrong branch in `gx-core` behind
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
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::OwnCostCardTypeClassesDropped,
    "own-cost-card-type-classes-dropped",
)];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::OwnCostCardTypeClassesDropped,
    &["106.6", "601.2g"],
    &["mana-for-artifact-abilities-pays-an-artifacts-mana-ability-while-paying"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::OwnCostCardTypeClassesDropped,
    "gx-core::control::activate::potential::coupled::classes",
)];
