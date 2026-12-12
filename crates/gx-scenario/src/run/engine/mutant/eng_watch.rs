// group: EngWatch + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_watch`: engine points for the
//! watched filters of a program ("a [filter] entered (died) under your control
//! this turn", #4400; CR 603.4, 608.2h, 700.4). A variant is a one-line wrong
//! branch in `gx-core` (or `gx-state`) behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngWatch;
    /// A permanent that dies counts for its owner's seat, not for the seat that
    /// controlled it on the battlefield (CR 700.4, 608.2h).
    DeathReadsOwner,
    /// A permanent that dies is tested after the batch as the card in the
    /// graveyard (its owner controls it there), not as it last was on the
    /// battlefield (CR 608.2h).
    DeathReadsGraveyardCard,
    /// A played land is not tested by a watch on entering: the land play keeps
    /// the quiet path (CR 305.1, 603.6a).
    LandPlayUnwatched,
    /// A watch's tally is not cleared as a turn begins (CR 500.4).
    TallyNeverCleared,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DeathReadsOwner, "watch-reads-owner"),
    (M::DeathReadsGraveyardCard, "watch-reads-graveyard-card"),
    (M::LandPlayUnwatched, "watch-skips-land-play"),
    (M::TallyNeverCleared, "watch-never-cleared"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DeathReadsOwner,
        &["608.2h"],
        &["a-stolen-creature-that-dies-counts-for-the-seat-that-controlled-it"],
    ),
    (
        M::DeathReadsGraveyardCard,
        &["608.2h"],
        &["a-stolen-creature-that-dies-counts-for-the-seat-that-controlled-it"],
    ),
    (
        M::LandPlayUnwatched,
        &["110.1"],
        &["a-land-played-this-turn-counts-as-a-land-entering-under-your-control"],
    ),
    (
        M::TallyNeverCleared,
        &["110.1"],
        &["a-land-played-this-turn-counts-as-a-land-entering-under-your-control"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DeathReadsOwner, "gx-core::act::tally"),
    (M::DeathReadsGraveyardCard, "gx-core::act::tally"),
    (M::LandPlayUnwatched, "gx-core::act::tally"),
    (M::TallyNeverCleared, "gx-state::event::emit::control"),
];
