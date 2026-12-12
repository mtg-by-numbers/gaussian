// group: EngTurnRule + HOMES + SCOPED + POINTS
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
    /// The row is owned by the ability's source, not by the object that
    /// resolves: a source gone as it resolves gives nothing, and one source
    /// that gives the rule twice keeps one row (wrong, CR 113.7a, 305.2).
    TurnRuleOwnedBySource,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TurnRuleCountsOnce, "turn-rule-counts-once"),
    (M::TurnRuleOwnedBySource, "turn-rule-owned-by-source"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const SACRIFICED: &str = "a-permanent-sacrificed-as-the-cost-still-gives-its-land-plays";
const TWICE: &str = "a-permanent-activated-twice-gives-its-land-plays-twice";
const GRANTS: &str = "a-rule-for-the-turn-gives-additional-land-plays-until-it-ends";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TurnRuleCountsOnce, &["305.2"], &[GRANTS]),
    (M::TurnRuleOwnedBySource, &["305.2"], &[SACRIFICED, TWICE]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TurnRuleCountsOnce, "gx-core::marks"),
    (M::TurnRuleOwnedBySource, "gx-core::exec"),
];
