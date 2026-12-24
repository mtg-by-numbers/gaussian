//! `gx-scenario::run::engine::mutant::r6_low`: engine points for the CR 1xx-7xx
//! chunk 6 low-numbered rules. A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    R6Low;
    /// An object created straight into a zone (an emblem) is controlled by
    /// another seat than the one that put it there (CR 109.4c).
    CreatedControlledByAnother,
    /// A face-down card in exile that a player plays is not turned face up
    /// before it is played (CR 406.3a).
    PlayedExileCardStaysDown,
    /// The spell a face-down exiled card becomes is checked for a legal target
    /// as the colourless face-down card, not as the face-up spell the target
    /// stage reads (CR 406.3a, 601.2c).
    CastSourceReadsFaceDown,
    /// A card an effect puts onto the battlefield under another player's
    /// control enters under its owner's control instead (CR 110.2a).
    EntersUnderItsOwner,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::CreatedControlledByAnother,
        "created-controlled-by-another-seat",
    ),
    (
        M::PlayedExileCardStaysDown,
        "played-exile-card-stays-face-down",
    ),
    (M::CastSourceReadsFaceDown, "cast-source-reads-face-down"),
    (M::EntersUnderItsOwner, "enters-under-its-owner"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CreatedControlledByAnother,
        &["109.4c"],
        &["an-emblem-is-controlled-by-the-player-who-makes-it"],
    ),
    (
        M::PlayedExileCardStaysDown,
        &["406.3a"],
        &["a-face-down-exiled-card-is-turned-face-up-to-be-played"],
    ),
    (
        M::CastSourceReadsFaceDown,
        &["406.3a"],
        &["a-face-down-exiled-card-is-cast-at-a-creature-its-own-subtype-may-target"],
    ),
    (
        M::EntersUnderItsOwner,
        &["110.2a", "601.1"],
        &[
            "a-card-put-onto-the-battlefield-under-your-control",
            "a-cast-only-permission-over-another-library-offers-no-land-play",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CreatedControlledByAnother, "gx-state::zone::reset_transient"),
    (M::PlayedExileCardStaysDown, "gx-core::control::cast::begin"),
    (M::CastSourceReadsFaceDown, "gx-core::target::source_face"),
    (M::EntersUnderItsOwner, "gx-state::event::emit::moves"),
];
