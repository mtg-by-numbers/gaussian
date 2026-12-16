// group: CrewPickList + HOMES + SCOPED + POINTS
//! Engine point: a crew or saddle cost taps each creature at its pick (CR 601.2h, 702.122a).

group! {
    CrewPickList;
    /// Taps each creature of a crew list the moment it is picked, instead of
    /// all of them at `DONE` as one payment.
    CrewTapsAtPick,
}

pub const POINTS: &[(M, &str)] = &[(M::CrewTapsAtPick, "crew-taps-at-pick")];
pub const ALL: &[(M, &[&str])] = &[];
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::CrewTapsAtPick,
    &["702.122a"],
    &["crew-picks-tap-nothing-until-done"],
)];
pub const HOMES: &[(M, &str)] = &[(
    M::CrewTapsAtPick,
    "gx-core::control::activate::costs::power",
)];
