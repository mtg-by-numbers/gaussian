//! `gx-scenario::run::engine::mutant::lo7_costs`: engine points for the hybrid
//! and Phyrexian symbols of a cast spell (CR 118.7e, 118.7f, 118.13a). A
//! variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    Lo7Costs;
    /// Every hybrid or Phyrexian symbol of a cast spell is paid its first way,
    /// whatever its controller chose (CR 118.13a).
    FlexChoiceIgnored,
    /// A spell with hybrid or Phyrexian symbols gets no cost reduction
    /// (CR 118.7e, 118.7f).
    FlexReductionSkipped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FlexChoiceIgnored, "flex-choice-ignored"),
    (M::FlexReductionSkipped, "flex-reduction-skipped"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FlexChoiceIgnored,
        &["118.13a"],
        &["a-hybrid-symbol-is-split-while-casting"],
    ),
    (
        M::FlexReductionSkipped,
        &["118.7e", "118.7f"],
        &[
            "a-reduction-applies-to-the-chosen-half-of-a-hybrid-symbol",
            "a-reduction-applies-to-the-chosen-colour-of-a-phyrexian-symbol",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FlexChoiceIgnored, "gx-core::control::cast::flex::apply_chosen"),
    (M::FlexReductionSkipped, "gx-core::control::cast::total"),
];
