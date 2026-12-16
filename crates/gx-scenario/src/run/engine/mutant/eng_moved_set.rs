//! Engine point for moved-set LKI reads (CR 608.2h, 400.7j; D-20261216-1).
// group: EngMovedSet + HOMES + SCOPED + POINTS

group! {
    EngMovedSet;
    /// `GET` with `prop::MOVED_LKI` reads the object as it exists now (CR 608.2h broken).
    MovedSetReadsNow,
    /// A `MOVE_SET` destroy ignores its cause bit 9 and lets a regeneration shield save the member (CR 701.19c broken).
    MoveSetIgnoresNoRegen,
}

pub const POINTS: &[(M, &str)] = &[
    (M::MovedSetReadsNow, "moved-set-reads-now"),
    (M::MoveSetIgnoresNoRegen, "move-set-ignores-no-regen"),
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
];
pub const HOMES: &[(M, &str)] = &[
    (M::MovedSetReadsNow, "gx-core::exec::each"),
    (M::MoveSetIgnoresNoRegen, "gx-core::exec::sets"),
];
