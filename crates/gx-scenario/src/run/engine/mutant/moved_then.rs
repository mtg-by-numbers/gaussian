// group: MovedThen + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::moved_then`: wrong engines for a move that goes to exile instead and
//! what is done with it, for a spell cast to be exiled so, and for two kinds of counters under one test. Compiled in a debug build only.

group! {
    MovedThen;
    /// A move goes to exile instead, and what is done with it is left out (CR 614.6).
    MoveBodyDropped,
    /// As many counters as the power of what moved are one (CR 614.6, 608.2h).
    MovePowerIsOne,
    /// The counters for two creatures that die at once are two events (CR 614.6, 700.1).
    MoveBodyPerObject,
    /// One text for all the objects that move at a time (CR 614.6).
    MoveOneText,
    /// The text behind a move is about the object that was to move (CR 614.6, 400.7).
    MoveTextOfWhatLeft,
    /// The card is asked whether it is exiled, and not the spell cast (CR 715.3a).
    CastExileAsksCard,
    /// Only one card of a melded permanent gets the counters put on it as it leaves (CR 713.8c).
    PileCountersOnOne,
    /// One kind of the counters under a condition comes without it (CR 614.12).
    PairWithoutTest,
    /// What a replacement exiles is not exiled with the source of it (CR 607.2a).
    MoveUnlinked,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::MoveBodyDropped, "replaced-move-body-dropped"),
    (M::MovePowerIsOne, "replaced-move-power-is-one"),
    (M::MoveBodyPerObject, "replaced-move-body-per-object"),
    (M::MoveOneText, "replaced-move-one-text"),
    (M::MoveTextOfWhatLeft, "replaced-move-text-of-what-left"),
    (M::CastExileAsksCard, "cast-exile-asks-the-card"),
    (M::PileCountersOnOne, "pile-counters-on-one-card"),
    (M::PairWithoutTest, "enter-pair0-if-ignored"),
    (M::MoveUnlinked, "replaced-move-unlinked"),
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
    (M::MoveBodyDropped, &["614.6"], &["each-creature-a-real-dean-exiles-asks-once-whether-its-player-pays-for-a-token", "a-real-dean-leaves-an-opponents-token-and-a-creature-of-its-own-player-to-die", "what-would-die-under-a-real-spell-is-exiled-and-each-comes-back-at-the-end-step", "a-real-hub-that-would-be-destroyed-is-exiled-and-gives-its-player-the-next-turn"]),
    (M::MoveOneText, &["614.6"], &["each-creature-a-real-dean-exiles-asks-once-whether-its-player-pays-for-a-token", "what-would-die-under-a-real-spell-is-exiled-and-each-comes-back-at-the-end-step"]),
    (M::MoveTextOfWhatLeft, &["614.6"], &["what-would-die-under-a-real-spell-is-exiled-and-each-comes-back-at-the-end-step"]),
    (M::CastExileAsksCard, &["614.1a"], &["a-card-a-real-thief-casts-is-exiled-when-countered-only-if-it-was-cast-as-a-sorcery"]),
    (M::PileCountersOnOne, &["713.8c"], &["both-cards-of-a-dying-melded-permanent-are-exiled-with-a-counter-of-a-real-knife"]),
    (M::PairWithoutTest, &["614.12"], &["a-real-spirit-enters-with-two-kinds-of-counters-not-with-four-untapped-lands"]),
    (M::MoveUnlinked, &["607.2a"], &["a-real-demon-casts-the-cards-it-exiled-for-life-equal-to-their-mana-value", "a-real-artifact-returns-one-creature-of-those-it-exiled", "a-real-wizard-returns-every-creature-it-exiled-at-its-players-upkeep"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MoveBodyDropped, "gx-core::replace::body"),
    (M::MovePowerIsOne, "gx-core::replace::body"),
    (M::MoveBodyPerObject, "gx-core::replace::body"),
    (M::MoveOneText, "gx-core::replace::body"),
    (M::MoveTextOfWhatLeft, "gx-core::replace::body"),
    (M::CastExileAsksCard, "gx-core::exec::sets::cast"),
    (M::PileCountersOnOne, "gx-core::act::quiet"),
    (M::PairWithoutTest, "gx-core::act::entering::own"),
    (M::MoveUnlinked, "gx-core::replace::body"),
];
