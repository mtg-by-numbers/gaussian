// group: EngFirstUpkeep + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_first_upkeep`: the engine point for a
//! trigger at the beginning of a player's first upkeep of the game (CR 503.1,
//! 603.2, 500.1; `docs/rules/500-505-turn-beginning-main.md`). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngFirstUpkeep;
    /// A first upkeep is read from the turns every seat has begun together,
    /// so only the starting player has one (CR 503.1, 500.1).
    FirstUpkeepReadsTheGameTurn,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::FirstUpkeepReadsTheGameTurn,
    "first-upkeep-reads-the-game-turn",
)];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const OWN: &str =
    "a-commanders-first-upkeep-trigger-fires-once-for-each-owner-from-the-command-zone";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] =
    &[(M::FirstUpkeepReadsTheGameTurn, &["503.1"], &[OWN])];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::FirstUpkeepReadsTheGameTurn,
    "gx-core::trigger::cond::turn_count",
)];
