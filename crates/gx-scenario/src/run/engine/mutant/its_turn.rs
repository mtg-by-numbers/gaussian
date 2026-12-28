// group: ItsTurn + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::its_turn`: wrong engines for a delayed trigger that waits for one
//! turn which is not the turn it is made in (`gx-core::trigger::its_turn`). Compiled in a debug build only.

group! {
    ItsTurn;
    /// It triggers at the first step of that kind, in whichever turn (CR 603.7a).
    TriggersInAnyTurn,
    /// Two extra turns that wait at once are one to their triggers (CR 603.7b).
    ExtraTurnsShareATag,
    /// When its player's next turn had no such step, the turn after that will do (CR 603.7b).
    WaitsForALaterTurn,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TriggersInAnyTurn, "its-turn-is-any-turn"),
    (M::ExtraTurnsShareATag, "extra-turns-share-a-tag"),
    (M::WaitsForALaterTurn, "its-turn-is-a-later-turn"),
];

/// No engine point is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// The CR ids and the scenarios each must fail on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TriggersInAnyTurn,
        &["513.1", "603.7c", "500.10"],
        &[
            "a-real-cantrip-draws-in-the-next-turn-and-not-in-an-upkeep-step-added-to-this-one",
            "a-real-cantrip-cast-in-an-added-upkeep-step-draws-in-the-next-turn",
            "a-real-cantrip-draws-in-the-extra-turn-that-comes-next",
            "a-real-charm-has-its-target-player-draw-in-the-next-turns-upkeep",
            "a-real-counterspell-gives-two-players-cards-in-the-next-turns-upkeep",
            "a-real-extra-turn-is-lost-at-its-own-end-step",
            "a-real-extra-turn-is-lost-in-that-turn-and-not-in-a-newer-extra-turn",
            "a-real-token-made-in-its-players-turn-goes-at-their-next-end-step",
        ],
    ),
    (
        M::ExtraTurnsShareATag,
        &["513.1"],
        &[
            "two-real-extra-turns-of-one-turn-are-each-lost-at-their-own-end-step",
            "a-real-extra-turn-spell-and-its-copy-are-lost-in-two-turns",
        ],
    ),
    (
        M::WaitsForALaterTurn,
        &["725.1", "500.11"],
        &[
            "a-real-token-stays-when-the-turn-it-waits-for-has-no-end-step",
            "a-real-cantrip-draws-nothing-when-the-next-turn-has-no-upkeep-step",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TriggersInAnyTurn, "gx-core::trigger::its_turn"),
    (M::ExtraTurnsShareATag, "gx-core::trigger::its_turn"),
    (M::WaitsForALaterTurn, "gx-core::trigger::its_turn"),
];
