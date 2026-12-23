// group: EngLeavesGraveyard + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_leaves_graveyard`: the engine points for
//! the "whenever a card leaves your graveyard" trigger (CR 603.10a, 404.1). A
//! variant is a one-line wrong branch behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngLeavesGraveyard;
    /// A graveyard-leaving row hears every card that changes zone, not only the
    /// ones that left a graveyard: a spell cast from a hand triggers it
    /// (CR 603.10a).
    LeavesGraveyardHearsAnyMove,
    /// The row's seat relation reads the seat that moved the card, not the
    /// graveyard's owner (CR 404.1, 108.3).
    LeavesGraveyardReadsMover,
    /// A card cast from a graveyard is heard as leaving it when the cast is finished, so
    /// a watcher sacrificed to pay for that cast misses it (CR 601.2a, 601.2h, 603.2).
    CardCastLeavesGraveyardAtTheEnd,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LeavesGraveyardHearsAnyMove, "leaves-graveyard-hears-any-move"),
    (M::LeavesGraveyardReadsMover, "leaves-graveyard-reads-mover"),
    (
        M::CardCastLeavesGraveyardAtTheEnd,
        "card-cast-leaves-graveyard-at-the-end",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LeavesGraveyardHearsAnyMove,
        &["601.2a"],
        &["a-cast-from-a-graveyard-triggers-once-and-an-undone-cast-never"],
    ),
    (
        M::LeavesGraveyardReadsMover,
        &["603.2"],
        &["a-graveyard-leaving-watcher-reads-the-graveyards-owner-not-the-mover"],
    ),
    (
        M::CardCastLeavesGraveyardAtTheEnd,
        &["702.34a"],
        &["a-watcher-sacrificed-to-pay-for-a-cast-from-the-graveyard-still-heard-it"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LeavesGraveyardHearsAnyMove, "gx-core::trigger::program"),
    (M::LeavesGraveyardReadsMover, "gx-core::trigger::program"),
    (
        M::CardCastLeavesGraveyardAtTheEnd,
        "gx-view::trig_index::rebuild",
    ),
];
