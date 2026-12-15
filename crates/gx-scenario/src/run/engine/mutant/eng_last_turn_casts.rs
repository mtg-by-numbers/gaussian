// group: EngLastTurnCasts + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_last_turn_casts`: engine points for
//! the spells cast in the turn before (CR 603.4, 601.2i, 500.1). A variant is a
//! one-line wrong branch in `gx-state` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngLastTurnCasts;
    /// The turn's most-cast tally reads only the active seat's casts, not every seat's (CR 603.4, 601.2i).
    LastTurnMaxActiveSeatOnly,
    /// The turn's most-cast tally adds every seat's casts instead of taking the most one seat cast (CR 603.4).
    LastTurnMaxSumsSeats,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LastTurnMaxActiveSeatOnly, "last-turn-max-active-seat-only"),
    (M::LastTurnMaxSumsSeats, "last-turn-max-sums-seats"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LastTurnMaxActiveSeatOnly,
        &["603.4"],
        &["a-real-werewolf-turns-back-only-after-a-player-casts-two-spells"],
    ),
    (
        M::LastTurnMaxSumsSeats,
        &["603.4"],
        &["a-real-werewolf-turns-back-only-after-a-player-casts-two-spells"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LastTurnMaxActiveSeatOnly, "gx-state::event::emit::control"),
    (M::LastTurnMaxSumsSeats, "gx-state::event::emit::control"),
];
