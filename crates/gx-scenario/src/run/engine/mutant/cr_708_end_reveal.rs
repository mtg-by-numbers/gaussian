// group: Cr708EndReveal + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_708_end_reveal`: engine point for CR 708.9 (the end of the game reveals what
//! lies face down). A variant is a one-line wrong branch in `gx-state` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    Cr708EndReveal;
    /// The game ends and nobody learns what lay face down (CR 708.9).
    GameEndHidesFaceDown,
    /// A face-down permanent that leaves the game with its owner is heard by nothing (CR 603.6c).
    FaceDownLeavingIsUnheard,
    /// The game ends and nobody learns what was foretold (CR 702.143f).
    ForetoldStaysHidden,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::GameEndHidesFaceDown, "game-end-hides-face-down"),
    (M::FaceDownLeavingIsUnheard, "face-down-leaving-with-its-owner-is-unheard"),
    (M::ForetoldStaysHidden, "foretold-cards-stay-hidden"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GameEndHidesFaceDown,
        &["708.9"],
        &[
            "the-end-of-the-game-shows-what-lies-face-down",
            "a-player-who-leaves-and-so-ends-the-game-shows-what-lies-face-down",
        ],
    ),
    (
        M::ForetoldStaysHidden,
        &["702.143f"],
        &[
            "a-real-foretold-card-is-shown-as-the-game-ends",
            "a-real-foretold-card-is-shown-as-its-owner-leaves-and-so-ends-the-game",
        ],
    ),
    (
        M::FaceDownLeavingIsUnheard,
        &["603.6c"],
        &["a-face-down-creature-that-leaves-the-game-with-its-owner-leaves-the-battlefield"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::GameEndHidesFaceDown, "gx-state::event::emit::faces"),
    (M::FaceDownLeavingIsUnheard, "gx-core::trigger::observe"),
    (M::ForetoldStaysHidden, "gx-state::event::emit::faces"),
];
