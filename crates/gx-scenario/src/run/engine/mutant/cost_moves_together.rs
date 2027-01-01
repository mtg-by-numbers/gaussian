// group: CostMovesTogether + HOMES + SCOPED + POINTS
//! Engine points: the objects one cost part takes, or the parts one action pays, move one by one (CR 603.2c,
//! 603.10a), or one object pays two of those parts (CR 118.3).
#![allow(clippy::enum_variant_names)]

group! {
    CostMovesTogether;
    /// Moves each object of a cost part ("sacrifice two creatures") in an event of its own.
    CostObjectsMoveOneByOne,
    /// Pays each part of one action ("sacrifice this creature and another one") in an event of its own.
    CostActionInTwoEvents,
    /// Lists an object for a part of one action that only an object picked already can pay.
    CostActionPaysTwiceWithOne,
}

pub const POINTS: &[(M, &str)] = &[
    (M::CostObjectsMoveOneByOne, "cost-objects-move-one-by-one"),
    (M::CostActionInTwoEvents, "cost-action-in-two-events"),
    (M::CostActionPaysTwiceWithOne, "cost-action-pays-twice-with-one"),
];
pub const ALL: &[(M, &[&str])] = &[];
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CostObjectsMoveOneByOne,
        &["118.3", "118.12", "603.6c", "701.61a", "702.138a"],
        &[
            "a-commander-and-the-watcher-sacrificed-together",
            "cards-exiled-by-a-forage-as-an-ability-resolves-leave-in-one-event",
            "cards-exiled-for-an-escape-leave-the-graveyard-in-one-event",
            "discard-two-as-a-cost-is-one-event",
            "forage-exiles-three-cards-as-one-event",
            "one-of-several-sacrificed-together-is-exiled-instead",
            "the-watcher-and-another-sacrificed-together",
            "the-watcher-and-another-sacrificed-together-for-an-ability",
            "two-cards-discarded-at-random-as-a-cost-are-one-event",
        ],
    ),
    (
        M::CostActionInTwoEvents,
        &["602.2b"],
        &[
            "a-real-card-and-two-others-leave-the-graveyard-in-one-event",
            "a-real-creature-and-the-one-its-cost-names-die-in-one-event",
            "a-real-creature-and-any-number-of-others-die-in-one-event",
        ],
    ),
    (
        M::CostActionPaysTwiceWithOne,
        &["118.3"],
        &["a-creature-of-two-colours-pays-one-part-of-three"],
    ),
];
pub const HOMES: &[(M, &str)] = &[
    (M::CostObjectsMoveOneByOne, "gx-core::control::choose::several"),
    (M::CostActionInTwoEvents, "gx-core::control::activate::costs::together"),
    (M::CostActionPaysTwiceWithOne, "gx-core::control::activate::costs::together"),
];
