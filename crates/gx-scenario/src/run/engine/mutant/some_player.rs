// group: SomePlayer + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::some_player`: the wrong engines of "if a
//! player ..." (CR 102.1, 102.3, 119.1, 603.4, 800.4a). Each is a one-line
//! wrong branch in `gx-core::trigger::cond` behind `gx_state::mutant::on("name")`
//! that `CoreEngine` turns on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"; a debug build only).

group! {
    SomePlayer;
    /// "A player lost N or more life this turn" reads the sum over the table,
    /// so two players who lost 2 each are one who lost 4 (wrong, CR 102.1).
    SomePlayerSumsTheTable,
    /// "A player ..." tests only the opponents, never the controller (wrong,
    /// CR 102.1).
    SomePlayerIsAnOpponentOnly,
    /// The lowest life total counts a player who has left the game, whose
    /// life reads as 0 (wrong, CR 800.4a).
    LowestLifeCountsTheDeparted,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SomePlayerSumsTheTable, "some-player-sums-the-table"),
    (M::SomePlayerIsAnOpponentOnly, "some-player-is-an-opponent-only"),
    (M::LowestLifeCountsTheDeparted, "lowest-life-counts-the-departed"),
];

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SomePlayerSumsTheTable,
        &["603.4"],
        &["a-player-who-lost-life-this-turn-satisfies-the-end-step-if"],
    ),
    (
        M::SomePlayerIsAnOpponentOnly,
        &["603.4"],
        &["a-player-who-lost-life-this-turn-satisfies-the-end-step-if"],
    ),
    (
        M::LowestLifeCountsTheDeparted,
        &["614.12"],
        &["a-land-enters-tapped-unless-a-player-has-low-life"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SomePlayerSumsTheTable, "gx-core::trigger::cond"),
    (M::SomePlayerIsAnOpponentOnly, "gx-core::trigger::cond"),
    (M::LowestLifeCountsTheDeparted, "gx-core::trigger::cond"),
];
