// group: MovedThen + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::moved_then`: wrong engines for a move that goes to exile instead and
//! what is done with it, and for two kinds of counters under one test. Compiled in a debug build only.

group! {
    MovedThen;
    /// A move goes to exile instead, and what is done with it is left out (CR 614.6).
    MoveBodyDropped,
    /// As many counters as the power of what moved are one (CR 614.6, 608.2h).
    MovePowerIsOne,
    /// The counters for two creatures that die at once are two events (CR 614.6, 700.1).
    MoveBodyPerObject,
    /// Only one card of a melded permanent gets the counters put on it as it leaves (CR 713.8c).
    PileCountersOnOne,
    /// One kind of the counters under a condition comes without it (CR 614.12).
    PairWithoutTest,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::MoveBodyDropped, "replaced-move-body-dropped"),
    (M::MovePowerIsOne, "replaced-move-power-is-one"),
    (M::MoveBodyPerObject, "replaced-move-body-per-object"),
    (M::PileCountersOnOne, "pile-counters-on-one-card"),
    (M::PairWithoutTest, "enter-pair0-if-ignored"),
];

/// No engine point is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// The CR ids and the scenarios each must fail on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::MoveBodyDropped, &["614.6"], &["a-real-dragon-is-exiled-with-three-counters-and-comes-back-at-the-third-upkeep", "a-real-knife-exiles-dying-creatures-with-a-counter-and-its-attack-counts-them", "a-real-knife-that-dies-with-other-creatures-exiles-the-opponents-with-a-counter", "a-real-ooze-exiles-a-dying-creature-and-grows-by-the-power-it-last-had", "a-real-ooze-exiles-a-dying-token-and-leaves-its-players-own-creature", "a-real-walker-exiles-what-would-go-to-an-opponents-graveyard-and-plays-one-of-it", "two-creatures-that-die-in-one-combat-give-a-real-ooze-all-their-power-at-once", "a-real-ooze-grows-for-a-commander-that-then-goes-to-the-command-zone"]),
    (M::MoveBodyDropped, &["616.1"], &["a-creature-another-effect-exiles-has-no-counter-of-a-real-knife", "one-of-two-real-oozes-exiles-a-creature-and-its-controller-says-which", "the-controller-of-a-real-dragon-picks-its-own-exile-before-another-effects"]),
    (M::MoveBodyDropped, &["713.8c"], &["both-cards-of-a-dying-melded-permanent-are-exiled-with-a-counter-of-a-real-knife"]),
    (M::MovePowerIsOne, &["614.6"], &["a-real-ooze-exiles-a-dying-creature-and-grows-by-the-power-it-last-had", "a-real-ooze-exiles-a-dying-token-and-leaves-its-players-own-creature", "two-creatures-that-die-in-one-combat-give-a-real-ooze-all-their-power-at-once", "a-real-ooze-grows-for-a-commander-that-then-goes-to-the-command-zone"]),
    (M::MoveBodyPerObject, &["614.6"], &["two-creatures-that-die-in-one-combat-give-a-real-ooze-all-their-power-at-once"]),
    (M::PileCountersOnOne, &["713.8c"], &["both-cards-of-a-dying-melded-permanent-are-exiled-with-a-counter-of-a-real-knife"]),
    (M::PairWithoutTest, &["614.12"], &["a-real-spirit-enters-with-two-kinds-of-counters-not-with-four-untapped-lands"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MoveBodyDropped, "gx-core::replace::body"),
    (M::MovePowerIsOne, "gx-core::replace::body"),
    (M::MoveBodyPerObject, "gx-core::replace::body"),
    (M::PileCountersOnOne, "gx-core::act::quiet"),
    (M::PairWithoutTest, "gx-core::act::entering::own"),
];
