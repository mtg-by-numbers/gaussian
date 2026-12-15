// group: EngMaxPerTurn + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_max_per_turn`: the engine points for
//! "activate no more than N times each turn" (CR 602.5, 602.5b). Each is a
//! one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    EngMaxPerTurn;
    /// No use of the turn is ever found, so the ability stays available
    /// however often it was activated (CR 602.5b).
    MaxPerTurnCountIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::MaxPerTurnCountIgnored, "max-per-turn-count-ignored")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::MaxPerTurnCountIgnored,
    &["602.5b"],
    &["an-ability-activated-no-more-than-twice-each-turn"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::MaxPerTurnCountIgnored,
    "gx-core::control::activate::costs::loyalty",
)];
