// group: ConvokePickList + HOMES + SCOPED + POINTS
//! Engine points of convoke and improvise: the window poses one CHOOSE per
//! object (CR 702.51a, 702.126a), gives up for mana a permanent it tapped
//! to pay (CR 601.2g, 601.2h), and settles which pips the tapped ones pay
//! without a look at the rest (CR 601.2h, 702.51a; #7012).

group! {
    ConvokePickList;
    /// Poses one `CHOOSE` per `(permanent, pip)` instead of one pick list.
    ConvokePerObject,
    /// A permanent the payment tapped for convoke or improvise is still
    /// sacrificed for mana afterwards in the same payment (CR 601.2g, 601.2h).
    TapPaidGivenUpForMana,
    /// The pips the tapped permanents pay are settled without a look at the pool and
    /// the other sources, so a payment they complete is undone (CR 601.2h, 702.51a).
    TapPayPipsWithoutTheRest,
    /// They are settled for what the pool pays now, though mana or another creature could
    /// still pay beside the first choice (CR 601.2g, 601.2h, 702.51a).
    TapPayPipsForThePoolFirst,
}

pub const POINTS: &[(M, &str)] = &[
    (M::ConvokePerObject, "convoke-per-object"),
    (M::TapPaidGivenUpForMana, "tap-paid-given-up-for-mana"),
    (M::TapPayPipsWithoutTheRest, "tap-pay-pips-without-the-rest"),
    (M::TapPayPipsForThePoolFirst, "tap-pay-pips-for-the-pool-first"),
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
    (
        M::TapPayPipsWithoutTheRest,
        &["601.2h", "702.51a"],
        &[
            "a-real-two-coloured-creature-convokes-for-the-colour-the-pool-lacks",
            "a-real-two-coloured-creature-convokes-for-the-colour-the-lands-to-come-lack",
            "a-real-two-coloured-creature-convokes-for-the-colour-a-source-that-costs-mana-lacks",
            "a-real-two-coloured-creature-convokes-beside-mana-only-a-multicoloured-spell-takes",
            "two-real-two-coloured-creatures-convoke-for-both-colours-the-pool-leaves",
        ],
    ),
    (
        M::TapPayPipsForThePoolFirst,
        &["601.2g", "702.51a"],
        &[
            "mana-in-the-pool-still-pays-for-a-source-after-a-real-two-coloured-creature-convokes",
            "a-second-real-creature-convokes-while-the-pool-could-pay-the-rest",
        ],
    ),
];
pub const HOMES: &[(M, &str)] = &[
    (M::ConvokePerObject, "gx-core::control::cast::convoke"),
    (M::TapPaidGivenUpForMana, "gx-core::control::cast::convoke::spent"),
    (M::TapPayPipsWithoutTheRest, "gx-core::control::cast::convoke::split"),
    (M::TapPayPipsForThePoolFirst, "gx-core::control::cast::convoke::split"),
];
