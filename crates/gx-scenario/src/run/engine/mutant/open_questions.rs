// group: OpenQuestions + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::open_questions`: a question that is open when a player leaves the game (CR
//! 800.4a): what it still asks about, and what goes on without an answer; debug builds only.

group! {
    OpenQuestions;
    /// A card of a shown hand is still offered though its owner left with it (wrong, CR 800.4a).
    ShownCardOutlivesItsOwner,
    /// The question of a player who left stays open: the order waits for their picks (wrong, CR 800.4a).
    OrderWaitsForADepartedPlayer,
    /// A permanent that left with its owner still asks for a player (wrong, CR 800.4a).
    PlayerChoiceOutlivesItsPermanent,
}

/// The `gx_state::mutant::on` name of each engine point.
pub const POINTS: &[(M, &str)] = &[
    (M::ShownCardOutlivesItsOwner, "shown-card-outlives-its-owner"),
    (
        M::OrderWaitsForADepartedPlayer,
        "order-waits-for-a-departed-player",
    ),
    (
        M::PlayerChoiceOutlivesItsPermanent,
        "player-choice-outlives-its-permanent",
    ),
];

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ShownCardOutlivesItsOwner,
        &["800.4"],
        &["a-choice-from-a-shown-hand-is-over-when-its-owner-left"],
    ),
    (
        M::OrderWaitsForADepartedPlayer,
        &["800.4"],
        &[
            "a-real-order-of-another-players-cards-is-the-next-players-when-the-chooser-left",
            "a-real-pick-among-another-players-top-cards-is-the-next-players-when-the-chooser-left",
        ],
    ),
    (
        M::PlayerChoiceOutlivesItsPermanent,
        &["800.4"],
        &["a-choice-of-a-player-goes-with-the-permanent-that-asks"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ShownCardOutlivesItsOwner, "gx-core::control::choose::set"),
    (
        M::OrderWaitsForADepartedPlayer,
        "gx-core::control::choose",
    ),
    (M::PlayerChoiceOutlivesItsPermanent, "gx-core::control::choose"),
];
