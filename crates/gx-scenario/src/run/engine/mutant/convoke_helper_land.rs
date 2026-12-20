// group: ConvokeHelperLand + HOMES + SCOPED + POINTS
//! Engine points of the kept supply beside convoke (CR 601.2f, 601.2g, 601.2h,
//! 702.51a; #6473): a mana ability whose cost taps another convoke candidate
//! may tap a creature other than the one the potential walk chose, and the one
//! the walk chose taps to pay; the supply is chosen against the total cost;
//! and every candidate a mix needs is tried, past the fourth.

group! {
    ConvokeHelperLand;
    /// Only the walk's own choice of the creature a leg taps is counted, so a
    /// creature whose colour a pip needs never convokes while another
    /// creature feeds the leg.
    LegKeepsWalkVictim,
    /// The printed cost alone chooses the supply, so a total that a cost
    /// change makes payable only by the other supply is refused.
    SupplyByPrintedCost,
    /// Only the first four candidates join a mix, so a fifth that the
    /// payment needs is never tried.
    MixesCapped,
}

pub const POINTS: &[(M, &str)] = &[
    (M::LegKeepsWalkVictim, "tap-pay-leg-keeps-walk-victim"),
    (M::SupplyByPrintedCost, "tap-pay-supply-by-printed-cost"),
    (M::MixesCapped, "tap-pay-mixes-capped"),
];
pub const ALL: &[(M, &[&str])] = &[];
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LegKeepsWalkVictim,
        &["702.51a", "601.2g"],
        &["a-real-helper-land-taps-the-creature-no-pip-needs-beside-convoke"],
    ),
    (
        M::SupplyByPrintedCost,
        &["702.51a", "601.2f"],
        &["a-real-convoke-supply-is-chosen-against-the-reduced-total"],
    ),
    (
        M::MixesCapped,
        &["702.51a", "601.2g"],
        &["a-real-fifth-creature-convokes-beside-an-outlet-taking-four"],
    ),
];
pub const HOMES: &[(M, &str)] = &[
    (M::LegKeepsWalkVictim, "gx-core::control::cast::convoke::kept"),
    (M::SupplyByPrintedCost, "gx-core::control::cast::convoke::kept"),
    (M::MixesCapped, "gx-core::control::cast::convoke::kept"),
];
