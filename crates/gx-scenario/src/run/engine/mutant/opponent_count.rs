// group: OpponentCount + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::opponent_count`: the wrong engines of
//! "an opponent has N cards in hand, or controls N permanents" (CR 102.2,
//! 603.4, 800.4a): wrong branches in `gx-core::trigger::cond::compare`
//! (docs/hld/16-scenarios.md, "Engine points").

group! {
    OpponentCount;
    /// "An opponent has ..." reads the opponents' counts added up, so two
    /// opponents with three cards each are one with six (wrong, CR 102.2).
    SomeOpponentSumsTheTable,
    /// A seat that has left the game is read like an opponent, its empty hand
    /// satisfying "no cards in hand" (wrong, CR 800.4a).
    ADepartedHandIsEmpty,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SomeOpponentSumsTheTable, "some-opponent-sums-the-table"),
    (M::ADepartedHandIsEmpty, "a-departed-hand-is-empty"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SomeOpponentSumsTheTable,
        &["603.4"],
        &[
            "a-player-with-one-card-in-hand-prepares-the-upkeep-source",
            "an-opponent-with-three-creatures-is-one-opponent-not-the-sum",
        ],
    ),
    (
        M::ADepartedHandIsEmpty,
        &["603.4"],
        &["a-seat-that-left-has-no-hand-for-a-hand-size-condition"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SomeOpponentSumsTheTable, "gx-core::trigger::cond"),
    (M::ADepartedHandIsEmpty, "gx-core::trigger::cond"),
];
