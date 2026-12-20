// group: ConvokeHelperLand + HOMES + SCOPED + POINTS
//! Engine points of a mana ability whose cost taps another convoke candidate
//! beside convoke (CR 601.2g, 601.2h, 702.51a; #6473): the leg may tap a
//! creature other than the one the potential walk chose, and the one the walk
//! chose taps to pay.

group! {
    ConvokeHelperLand;
    /// Only the walk's own choice of the creature a leg taps is counted, so a
    /// creature whose colour a pip needs never convokes while another
    /// creature feeds the leg.
    LegKeepsWalkVictim,
}

pub const POINTS: &[(M, &str)] = &[(M::LegKeepsWalkVictim, "tap-pay-leg-keeps-walk-victim")];
pub const ALL: &[(M, &[&str])] = &[];
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::LegKeepsWalkVictim,
    &["702.51a", "601.2g"],
    &["a-real-helper-land-taps-the-creature-no-pip-needs-beside-convoke"],
)];
pub const HOMES: &[(M, &str)] = &[(M::LegKeepsWalkVictim, "gx-core::control::cast::convoke::kept")];
