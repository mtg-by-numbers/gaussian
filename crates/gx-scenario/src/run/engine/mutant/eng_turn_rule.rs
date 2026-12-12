//! `gx-scenario::run::engine::mutant::eng_turn_rule`: engine points for the
//! rules an effect gives a seat for the turn (CR 611.2a, 305.2, 514.2). A
//! variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngTurnRule;
    /// Two grants of one rule count as one: the number of the first row is the
    /// whole of it (wrong, CR 305.2).
    TurnRuleCountsOnce,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TurnRuleCountsOnce, "turn-rule-counts-once"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const GRANTS: &str = "a-rule-for-the-turn-gives-additional-land-plays-until-it-ends";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TurnRuleCountsOnce, &["305.2"], &[GRANTS]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TurnRuleCountsOnce, "gx-core::marks"),
];
