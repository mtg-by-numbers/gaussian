// group: ConvokePickList + HOMES + SCOPED + POINTS
//! Engine points of convoke and improvise: the window poses one CHOOSE per
//! object (CR 702.51a, 702.126a), and gives up for mana a permanent it tapped
//! to pay (CR 601.2g, 601.2h).

group! {
    ConvokePickList;
    /// Poses one `CHOOSE` per `(permanent, pip)` instead of one pick list.
    ConvokePerObject,
    /// A permanent the payment tapped for convoke or improvise is still
    /// sacrificed for mana afterwards in the same payment (CR 601.2g, 601.2h).
    TapPaidGivenUpForMana,
}

pub const POINTS: &[(M, &str)] = &[
    (M::ConvokePerObject, "convoke-per-object"),
    (M::TapPaidGivenUpForMana, "tap-paid-given-up-for-mana"),
];
pub const ALL: &[(M, &[&str])] = &[];
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ConvokePerObject,
        &["702.51a", "702.126a"],
        &["convoke-taps-creatures-to-pay", "improvise-taps-artifacts-for-generic"],
    ),
    (
        M::TapPaidGivenUpForMana,
        &["601.2g"],
        &[
            "a-creature-tapped-for-convoke-is-not-sacrificed-for-mana",
            "an-artifact-tapped-for-improvise-is-not-sacrificed-for-mana",
        ],
    ),
];
pub const HOMES: &[(M, &str)] = &[
    (M::ConvokePerObject, "gx-core::control::cast::convoke"),
    (M::TapPaidGivenUpForMana, "gx-core::control::cast::convoke::spent"),
];
