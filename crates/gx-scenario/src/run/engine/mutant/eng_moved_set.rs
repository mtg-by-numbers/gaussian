//! Engine point for moved-set LKI reads (CR 608.2h, 400.7j; D-20261216-1).
// group: EngMovedSet + HOMES + SCOPED + POINTS

group! {
    EngMovedSet;
    /// `GET` with `prop::MOVED_LKI` reads the object as it exists now (CR 608.2h broken).
    MovedSetReadsNow,
}

pub const POINTS: &[(M, &str)] = &[(M::MovedSetReadsNow, "moved-set-reads-now")];
pub const ALL: &[(M, &[&str])] = &[];
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::MovedSetReadsNow,
    &["608.2h"],
    &[
        "a-real-exile-sweep-reads-last-controller-and-power",
        "a-real-destroy-sweep-counts-each-last-controller-skipping-regenerated",
    ],
)];
pub const HOMES: &[(M, &str)] = &[(M::MovedSetReadsNow, "gx-core::exec::each")];
