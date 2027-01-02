//! Engine point for moved-set LKI reads (CR 608.2h, 400.7j; D-20261216-1).
// group: EngMovedSet + HOMES + SCOPED + POINTS

group! {
    EngMovedSet;
    /// `GET` with `prop::MOVED_LKI` reads the object as it exists now (CR 608.2h broken).
    MovedSetReadsNow,
    /// A `MOVE_SET` destroy ignores its cause bit 9 and lets a regeneration shield save the member (CR 701.19c broken).
    MoveSetIgnoresNoRegen,
    /// The cards an exile from libraries had no room for in its first batch are an event of their own (CR 101.4 broken).
    LargeExileIsManyEvents,
    /// A mill too large for one batch is cut inside a library that a batch holds whole (CR 614.5 broken).
    LargeMillCutsALibrary,
    /// A card a replacement put back into its library is taken for one that moved (CR 614.5 broken).
    CardPutBackIsCollected,
    /// The trigger for the first player who milled stands for the players of a later batch too (CR 603.2c broken).
    OneMillerPendsForAll,
    /// A trigger that waits counts the milled cards of its event's first batch alone (CR 603.2c broken).
    LaterMilledCardsUncounted,
    /// "Plus four" is added to the first batch of a mill that goes on, from the cards that go anyway (CR 614.5 broken).
    LargeMillRaisedBeforeItsEnd,
}

pub const POINTS: &[(M, &str)] = &[
    (M::MovedSetReadsNow, "moved-set-reads-now"),
    (M::MoveSetIgnoresNoRegen, "move-set-ignores-no-regen"),
    (M::LargeExileIsManyEvents, "large-exile-is-many-events"),
    (M::LargeMillCutsALibrary, "large-mill-cuts-a-library"),
    (M::CardPutBackIsCollected, "card-put-back-is-collected"),
    (M::OneMillerPendsForAll, "one-miller-pends-for-all"),
    (M::LaterMilledCardsUncounted, "later-milled-cards-uncounted"),
    (M::LargeMillRaisedBeforeItsEnd, "large-mill-raised-before-its-end"),
];
const LARGE: &str = "a-real-mill-of-more-cards-than-a-batch-holds-is-one-event";
const COUNTED: &str = "a-real-spell-counts-every-card-of-a-mill-larger-than-a-batch";
const EXILED: &str = "a-real-mill-larger-than-a-batch-goes-to-exile-instead";
const RAISED: &str = "a-real-mill-of-four-more-cards-is-raised-once-beside-another-large-one";
const PUT_BACK: &str = "a-real-card-shuffled-back-from-a-large-reveal-is-not-put-away-again";
const ALL_COUNTED: &[&str] = &[
    "a-real-mill-of-360-cards-by-four-players-is-one-trigger-that-counts-them-all",
    "a-real-mill-of-360-nonland-cards-by-eight-players-makes-360-tokens",
    "a-real-mill-in-two-batches-gives-a-target-for-each-card-of-both",
    "a-real-doubled-mill-of-four-players-is-counted-whole",
    "a-real-mill-in-batches-of-a-short-library-counts-what-was-there",
    "a-real-mill-in-batches-is-counted-by-a-copied-ability-too",
    "a-real-mill-in-batches-into-exile-is-counted",
];
const RAISED_LATE: &str = "a-real-mill-of-four-more-cards-than-162-goes-past-a-batch-once";
pub const ALL: &[(M, &[&str])] = &[];
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MovedSetReadsNow,
        &["608.2h"],
        &[
            "a-real-exile-sweep-reads-last-controller-and-power",
            "a-real-destroy-sweep-counts-each-last-controller-skipping-regenerated",
            "a-real-artifact-sweep-gains-each-last-controller-the-mana-value",
        ],
    ),
    (
        M::MoveSetIgnoresNoRegen,
        &["608.2h"],
        &["a-real-no-regen-sweep-makes-each-last-controller-a-token-per-creature"],
    ),
    (
        M::LargeExileIsManyEvents,
        &["406.1"],
        &[
            "a-real-exile-more-than-80-cards-face-down-from-libraries",
            "a-real-exile-of-two-large-libraries-face-down-is-one-event",
        ],
    ),
    (M::LargeExileIsManyEvents, &["701.17a"], &[LARGE, RAISED, COUNTED, EXILED]),
    (M::LargeExileIsManyEvents, &["701.20b"], &[PUT_BACK]),
    (M::LargeMillCutsALibrary, &["701.17a"], &[RAISED]),
    (M::CardPutBackIsCollected, &["701.20b"], &[PUT_BACK]),
    (M::OneMillerPendsForAll, &["701.17a"], &[LARGE]),
    (M::LaterMilledCardsUncounted, &["701.17a"], ALL_COUNTED),
    (M::LargeMillRaisedBeforeItsEnd, &["701.17a"], &[RAISED_LATE]),
];
pub const HOMES: &[(M, &str)] = &[
    (M::MovedSetReadsNow, "gx-core::exec::each"),
    (M::MoveSetIgnoresNoRegen, "gx-core::exec::sets"),
    (M::LargeExileIsManyEvents, "gx-core::exec::sets"),
    (M::LargeMillCutsALibrary, "gx-core::exec::sets"),
    (M::CardPutBackIsCollected, "gx-core::replace::zone_redirect"),
    (M::OneMillerPendsForAll, "gx-core::trigger::group"),
    (M::LaterMilledCardsUncounted, "gx-core::trigger::group"),
    (M::LargeMillRaisedBeforeItsEnd, "gx-core::replace::milled"),
];
