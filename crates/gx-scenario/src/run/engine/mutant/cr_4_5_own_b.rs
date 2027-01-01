// group: Cr45OwnB + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_4_5_own_b`: a wrong engine of its own
//! for ids of sections 4 and 5 whose only kill belonged to a neighbour id
//! (#4806). Each row names exactly one id. All are engine points in `gx-core` behind
//! `gx_state::mutant::on("name")` (debug builds only).


group! {
    Cr45OwnB;
    /// A move meets only the replacement effects of the moving object (CR 400.6).
    MoveReplacementsOwnOnly,
    /// A land play is put on the stack, not onto the battlefield (CR 405.6d).
    LandPlayUsesStack,
    /// A postcombat main phase adds lore counters too (CR 505.4).
    LoreAlsoPostcombat,
    /// A seat that is not the active seat may play a land (CR 505.6b).
    LandPlayAnySeat,
    /// "Whenever a player plays a land" hears a land an effect puts there too (CR 305.4).
    LandPlayHearsAnyEntry,
    /// "Whenever an opponent plays a land" asks who owns the land, not who played it (CR 305.1).
    LandPlayReadsOwner,
    /// "Whenever an opponent plays a land" does not hear a play whose land is put elsewhere instead
    /// (CR 305.1, 614.6 broken).
    LandPlayHeardOnlyAsItEnters,
    /// Such a land is asked for its front face, whichever was played (CR 712.9 broken).
    LandPutElsewhereReadsItsFront,
    /// A land that is put elsewhere instead uses up no land play (CR 305.2 broken).
    LandPutElsewhereIsNoPlay,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::MoveReplacementsOwnOnly, "zone-move-own-replacements-only"),
    (M::LandPlayUsesStack, "land-play-uses-stack"),
    (M::LoreAlsoPostcombat, "lore-step-also-postcombat"),
    (M::LandPlayAnySeat, "land-play-any-seat"),
    (M::LandPlayHearsAnyEntry, "land-play-hears-any-entry"),
    (M::LandPlayReadsOwner, "land-play-reads-owner"),
    (M::LandPlayHeardOnlyAsItEnters, "land-play-heard-only-as-it-enters"),
    (M::LandPutElsewhereReadsItsFront, "land-put-elsewhere-reads-its-front"),
    (M::LandPutElsewhereIsNoPlay, "land-put-elsewhere-is-no-play"),
];

/// No row is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its one CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LandPlayHearsAnyEntry,
        &["603.1"],
        &["a-land-an-effect-puts-onto-the-battlefield-is-not-played"],
    ),
    (
        M::LandPlayReadsOwner,
        &["603.1"],
        &["a-land-played-from-exile-is-played-by-the-player-who-plays-it"],
    ),
    (
        M::LandPlayHeardOnlyAsItEnters,
        &["305.1", "614.6"],
        &[
            "a-played-land-that-is-exiled-instead-was-played",
            "a-played-land-that-goes-to-a-graveyard-instead-is-heard-for-both",
            "a-played-land-that-goes-back-to-a-hand-instead-is-asked-as-it-was-played",
        ],
    ),
    (
        M::LandPutElsewhereReadsItsFront,
        &["305.1"],
        &["a-played-land-that-goes-back-to-a-hand-instead-is-asked-as-it-was-played"],
    ),
    (
        M::LandPutElsewhereIsNoPlay,
        &["305.2"],
        &["a-played-land-that-is-exiled-instead-was-played"],
    ),
    (M::MoveReplacementsOwnOnly, &["400.6"], &["die-replaced-by-exile"]),
    (M::LandPlayUsesStack, &["405.6d"], &["a-special-action-does-not-use-the-stack"]),
    (M::LandPlayUsesStack, &["701.18a"], &["playing-a-land-puts-it-onto-the-battlefield"]),
    (
        M::LoreAlsoPostcombat,
        &["505.4"],
        &["a-saga-gets-one-lore-counter-a-turn-from-the-precombat-main-only"],
    ),
    (M::LandPlayAnySeat, &["505.6b"], &["no-land-in-another-players-turn"]),
];

/// The module each wrong engine breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (M::MoveReplacementsOwnOnly, "gx-core::replace"),
    (M::LandPlayUsesStack, "gx-core::control::land"),
    (M::LoreAlsoPostcombat, "gx-core::control::step::lore"),
    (M::LandPlayAnySeat, "gx-core::legal"),
    (M::LandPlayHearsAnyEntry, "gx-core::trigger::program"),
    (M::LandPlayReadsOwner, "gx-core::trigger::program"),
    (M::LandPlayHeardOnlyAsItEnters, "gx-core::trigger::observe"),
    (M::LandPutElsewhereReadsItsFront, "gx-core::trigger::program"),
    (M::LandPutElsewhereIsNoPlay, "gx-state::event::emit"),
];
