// group: FlipCards + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::flip_cards`: the wrong engines of flip cards as cards
//! (CR 710, 707.2, 701.27a). Each is a one-line wrong branch behind
//! `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points"), or the wrong
//! lowering behind `toggle::on("name")` in `gx-front::lower::faces`. Compiled in a debug build only.

group! {
    FlipCards;
    /// The lower half has no mana cost, so a flipped permanent has no colour (wrong, CR 710.1c).
    LowerHalfHasNoCost,
    /// What transforms a permanent turns a flip card (wrong, CR 701.27a).
    FlipCardTransforms,
    /// A copy of a flipped permanent has the lower half (wrong, CR 707.2).
    CopyOfAFlippedIsFlipped,
    /// A flipped permanent shows the upper half of the flip card it copies (wrong, CR 710.2).
    FlippedCopyShowsUpperHalf,
    /// A permanent that copies a flip card never flips (wrong, CR 710.4).
    CopyOfAFlipCardNeverFlips,
}

/// The `toggle` name of the wrong lowering, for `Mutation::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::LowerHalfHasNoCost => Some("lower-half-has-no-cost"),
        _ => None,
    }
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FlipCardTransforms, "flip-card-transforms"),
    (M::CopyOfAFlippedIsFlipped, "copy-of-a-flipped-is-flipped"),
    (M::FlippedCopyShowsUpperHalf, "flipped-copy-shows-upper-half"),
    (M::CopyOfAFlipCardNeverFlips, "copy-of-a-flip-card-never-flips"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LowerHalfHasNoCost,
        &["710.1c"],
        &["a-real-flipped-creature-keeps-its-colour-and-cost"],
    ),
    (
        M::FlipCardTransforms,
        &["701.27a"],
        &["a-real-flip-card-does-not-transform"],
    ),
    (
        M::CopyOfAFlippedIsFlipped,
        &["710.2"],
        &["a-real-copy-of-a-flipped-permanent-is-not-flipped"],
    ),
    (
        M::FlippedCopyShowsUpperHalf,
        &["710.2"],
        &[
            "a-real-flipped-creature-copies-a-flip-card-as-its-flipped-half",
            "a-real-card-that-returns-flipped-copies-as-the-flipped-half",
        ],
    ),
    (
        M::CopyOfAFlipCardNeverFlips,
        &["710.1b"],
        &["a-real-copy-of-a-flip-card-flips-and-its-own-card-does-not"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LowerHalfHasNoCost, "gx-front::lower::faces"),
    (M::FlipCardTransforms, "gx-core::exec::faces::turn"),
    (M::CopyOfAFlippedIsFlipped, "gx-core::exec::faces::door"),
    (M::FlippedCopyShowsUpperHalf, "gx-view::chars::copy"),
    (M::CopyOfAFlipCardNeverFlips, "gx-core::exec::faces::turn"),
];
