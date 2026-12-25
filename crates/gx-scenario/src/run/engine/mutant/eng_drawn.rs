// group: EngDrawn + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_drawn`: the engine point for the draws that
//! take the place of one draw (CR 121.2, 614.11a). The variant is a one-line wrong
//! branch in `gx-core` behind `gx_state::mutant::on("name")`, compiled in a debug
//! build only.

group! {
    EngDrawn;
    /// A later draw is asked with the hand and the library the first one found
    /// (wrong, CR 614.11a).
    LaterDrawAskedAsFirst,
    /// A win in place of a draw ends the draws after it although an effect says
    /// that player can't win (wrong, CR 101.2, 121.2).
    ForbiddenWinEndsDraws,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LaterDrawAskedAsFirst, "later-draw-asked-as-first"),
    (M::ForbiddenWinEndsDraws, "forbidden-win-ends-the-draws"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LaterDrawAskedAsFirst,
        &["614.11a"],
        &[
            "a-later-draw-finds-the-card-drawn-before-it-in-hand",
            "a-draw-made-two-takes-the-last-card-and-then-wins",
        ],
    ),
    (
        M::ForbiddenWinEndsDraws,
        &["614.11"],
        &["a-real-forbidden-win-still-loses-the-life-after-the-draw"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LaterDrawAskedAsFirst, "gx-core::replace::drawn"),
    (M::ForbiddenWinEndsDraws, "gx-core::replace::drawn"),
];
