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
}

pub const POINTS: &[(M, &str)] = &[
    (M::MovedSetReadsNow, "moved-set-reads-now"),
    (M::MoveSetIgnoresNoRegen, "move-set-ignores-no-regen"),
    (M::LargeExileIsManyEvents, "large-exile-is-many-events"),
];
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
];
pub const HOMES: &[(M, &str)] = &[
    (M::MovedSetReadsNow, "gx-core::exec::each"),
    (M::MoveSetIgnoresNoRegen, "gx-core::exec::sets"),
    (M::LargeExileIsManyEvents, "gx-core::exec::sets"),
];
