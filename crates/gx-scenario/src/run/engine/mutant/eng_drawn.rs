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
    /// What may replace a later draw is looked at, and asked, before the first one is made (wrong,
    /// CR 121.2).
    LaterDrawLookedAtFirst,
    /// The effects already applied to a later draw keep the numbers they had before the first one
    /// was made, and are other effects then (wrong, CR 614.5).
    WaitingDrawKeepsOldNumbers,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LaterDrawAskedAsFirst, "later-draw-asked-as-first"),
    (M::ForbiddenWinEndsDraws, "forbidden-win-ends-the-draws"),
    (M::LaterDrawLookedAtFirst, "later-draw-looked-at-first"),
    (M::WaitingDrawKeepsOldNumbers, "waiting-draw-keeps-old-numbers"),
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
    (
        M::LaterDrawLookedAtFirst,
        &["121.7"],
        &["a-real-doubled-draw-is-made-before-dredge-is-asked-for-the-second"],
    ),
    (
        M::LaterDrawLookedAtFirst,
        &["121.6b"],
        &["a-real-doubled-draw-may-dredge-the-card-its-first-dredge-milled"],
    ),
    (
        M::LaterDrawLookedAtFirst,
        &["121.7"],
        &["a-player-who-leaves-at-dredge-for-the-second-of-two-draws-has-drawn-the-first"],
    ),
    (
        M::LaterDrawLookedAtFirst,
        &["614.6"],
        &["a-first-draw-made-two-is-followed-by-one-that-is-not-the-first"],
    ),
    (
        M::WaitingDrawKeepsOldNumbers,
        &["614.5"],
        &["a-real-doubled-draw-is-not-doubled-again-when-its-dredge-leaves-the-graveyard"],
    ),
    (
        M::WaitingDrawKeepsOldNumbers,
        &["903.9b"],
        &["a-commander-sent-home-from-a-doubled-draw-leaves-the-next-card-to-the-second"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LaterDrawAskedAsFirst, "gx-core::replace::drawn"),
    (M::ForbiddenWinEndsDraws, "gx-core::replace::drawn"),
    (M::LaterDrawLookedAtFirst, "gx-core::replace::drawn"),
    (
        M::WaitingDrawKeepsOldNumbers,
        "gx-core::control::replace::rebuild::keyed",
    ),
];
