// group: CostMovesTogether + HOMES + SCOPED + POINTS
//! Engine point: the objects one cost part takes move one by one (CR 603.2c, 603.10a).

group! {
    CostMovesTogether;
    /// Moves each object of a cost part ("sacrifice two creatures") in an event of its own.
    CostObjectsMoveOneByOne,
}

pub const POINTS: &[(M, &str)] = &[(
    M::CostObjectsMoveOneByOne,
    "cost-objects-move-one-by-one",
)];
pub const ALL: &[(M, &[&str])] = &[];
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::CostObjectsMoveOneByOne,
    &["118.3", "603.6c", "702.138a"],
    &[
        "a-commander-and-the-watcher-sacrificed-together",
        "cards-exiled-for-an-escape-leave-the-graveyard-in-one-event",
        "discard-two-as-a-cost-is-one-event",
        "one-of-several-sacrificed-together-is-exiled-instead",
        "the-watcher-and-another-sacrificed-together",
        "the-watcher-and-another-sacrificed-together-for-an-ability",
    ],
)];
pub const HOMES: &[(M, &str)] = &[(
    M::CostObjectsMoveOneByOne,
    "gx-core::control::choose::several",
)];
