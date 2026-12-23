// group: CostShuffle + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cost_shuffle`: engine points for the shuffle of a card that pays a cost and
//! shuffles itself into its owner's library instead (`gx-core::control::step`; CR 614.6, 701.24a). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on
//! for each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    CostShuffle;
    /// The library keeps its order (wrong, CR 701.24a).
    CostShuffleKeepsTheOrder,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::CostShuffleKeepsTheOrder,
    "cost-shuffle-ignores-the-chance-source",
)];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::CostShuffleKeepsTheOrder,
    &["614.6", "701.24a"],
    &[
        "a-card-discarded-by-an-ability-shuffles-itself-away-from-the-tape",
        "a-card-discarded-to-pay-for-a-spell-shuffles-itself-away-from-the-tape",
        "a-card-discarded-to-pay-for-an-ability-shuffles-itself-away-from-the-tape",
        "a-creature-sacrificed-to-pay-for-a-spell-shuffles-itself-away-from-the-tape",
        "a-creature-sacrificed-to-pay-for-an-ability-shuffles-itself-away-from-the-tape",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::CostShuffleKeepsTheOrder, "gx-core::control")];
