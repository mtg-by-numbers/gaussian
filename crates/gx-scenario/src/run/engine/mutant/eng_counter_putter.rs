//! `gx-scenario::run::engine::mutant::eng_counter_putter`: the engine point for
//! the player who puts counters (CR 122.6, 122.6a). A variant is a one-line
//! wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngCounterPutter;
    /// The `ADD_COUNTERS` row names no putting seat, so "you put counters"
    /// hears whoever holds the turn (CR 122.6a broken).
    OpNamesNoPutter,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::OpNamesNoPutter, "add-counters-op-names-no-putter")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::OpNamesNoPutter,
    &["122.6a", "122.6"],
    &["an-add-counters-op-names-the-player-who-puts-them"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::OpNamesNoPutter, "gx-core::exec::seat_ops")];
