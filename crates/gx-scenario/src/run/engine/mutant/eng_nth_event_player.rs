// group: EngNthEventPlayer + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_nth_event_player`: the engine points
//! of "the Nth time this turn" read in the event's player's tally (CR 603.2,
//! 121.2, 601.2i). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngNthEventPlayer;
    /// A draw or a cast reads the controller's own tally, not
    /// the tally of the player the event names (wrong, CR 603.2, 121.2).
    NthDrawReadsController,
    /// "A noncreature spell" counts every spell cast, a creature spell too
    /// (wrong, CR 601.2i, 205.2a).
    NthCastCountsCreatures,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::NthDrawReadsController, "nth-draw-reads-controller"),
    (M::NthCastCountsCreatures, "nth-cast-counts-creatures"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::NthDrawReadsController,
        &["121.2"],
        &["an-opponents-second-card-triggers-once-and-not-for-your-own"],
    ),
    (
        M::NthCastCountsCreatures,
        &["603.2h"],
        &["a-first-noncreature-spell-each-turn-ignores-creature-spells"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::NthDrawReadsController, "gx-core::trigger::cond::nth"),
    (M::NthCastCountsCreatures, "gx-core::trigger::cond::nth"),
];
