// group: EngCostOrder + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_cost_order`: the engine point for the
//! order in which a total cost takes its increases and its reductions (CR
//! 601.2f, 118.7a; `docs/rules/600-601-casting.md`). A variant is a one-line
//! wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngCostOrder;
    /// The reductions of a total are taken before its increases are added, so
    /// a reduction that ran out of generic mana does not reach the increase
    /// (CR 601.2f, 118.7a).
    IncreaseAfterReduction,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::IncreaseAfterReduction, "increase-after-reduction")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const OWN: &str = "a-real-cost-increase-is-applied-before-a-devotion-cost-reduction";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] =
    &[(M::IncreaseAfterReduction, &["601.2f"], &[OWN])];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::IncreaseAfterReduction, "gx-core::cost")];
