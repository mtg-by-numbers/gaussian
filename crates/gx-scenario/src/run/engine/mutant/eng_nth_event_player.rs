// group: EngNthEventPlayer + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_nth_event_player`: the engine points
//! of "the Nth time this turn" read in the event's player's tally (CR 603.2,
//! 121.2, 601.2i, 119.3, 102.1). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngNthEventPlayer;
    /// A draw, a cast or a loss of life reads the controller's own tally, not
    /// the tally of the player the event names (wrong, CR 603.2, 121.2).
    NthDrawReadsController,
    /// "A noncreature spell" counts every spell cast, a creature spell too
    /// (wrong, CR 601.2i, 205.2a).
    NthCastCountsCreatures,
    /// "During each of their turns" asks no question of whose turn it is: a
    /// loss of life in another player's turn is the first of the turn (wrong,
    /// CR 102.1, 119.3).
    FirstLifeLossAnyTurn,
    /// "The first spell of a turn" counts each player's own (wrong, CR 603.1): the first spell of a
    /// second player triggers too.
    NthOfTurnCountsEachPlayer,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::NthDrawReadsController, "nth-draw-reads-controller"),
    (M::NthCastCountsCreatures, "nth-cast-counts-creatures"),
    (M::FirstLifeLossAnyTurn, "first-life-loss-any-turn"),
    (M::NthOfTurnCountsEachPlayer, "nth-of-turn-counts-each-player"),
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
    (
        M::FirstLifeLossAnyTurn,
        &["603.2h"],
        &["an-opponents-first-life-loss-in-their-own-turn-triggers-once"],
    ),
    (
        M::NthOfTurnCountsEachPlayer,
        &["603.1"],
        &[
            "a-real-first-noncreature-spell-of-a-turn-is-one-for-all-players",
            "a-real-first-noncreature-spell-of-a-turn-is-counted-anew-each-turn",
            "a-real-permanent-that-came-later-does-not-hear-the-second-spell-of-the-turn",
            "a-real-fourth-spell-of-a-turn-is-counted-over-all-players-and-not-for-a-copy",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::NthDrawReadsController, "gx-core::trigger::cond::nth"),
    (M::NthCastCountsCreatures, "gx-core::trigger::cond::nth"),
    (M::FirstLifeLossAnyTurn, "gx-core::trigger::cond::nth"),
    (M::NthOfTurnCountsEachPlayer, "gx-core::trigger::cond::nth"),
];
