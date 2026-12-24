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
    /// Where it is not known whether the rest beside the first choice can be paid, that choice
    /// stands although the rest beside another surely can (CR 601.2g, 702.51a).
    TapPayPipsKeptInDoubt,
    /// The payment judge counts life that a mana ability takes besides its cost as there to pay with
    /// (CR 119.4, 601.2g).
    JudgeLifeLostIsThereToPay,
    /// The payment judge doubts a plan for the life that a creature's mana ability would take, though
    /// the creature is only tapped to help pay (CR 702.51a).
    JudgeATapToHelpLosesLife,
}

pub const POINTS: &[(M, &str)] = &[
    (M::ConvokePerObject, "convoke-per-object"),
    (M::TapPaidGivenUpForMana, "tap-paid-given-up-for-mana"),
    (M::TapPayPipsWithoutTheRest, "tap-pay-pips-without-the-rest"),
    (M::TapPayPipsForThePoolFirst, "tap-pay-pips-for-the-pool-first"),
    (M::TapPayPipsKeptInDoubt, "tap-pay-pips-kept-in-doubt"),
    (M::JudgeLifeLostIsThereToPay, "judge-life-lost-is-there-to-pay"),
    (M::JudgeATapToHelpLosesLife, "judge-a-tap-to-help-loses-life"),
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
    (
        M::TapPayPipsKeptInDoubt,
        &["601.2g", "702.51a"],
        &["a-two-coloured-creature-convokes-for-the-colour-only-a-life-payment-after-a-life-loss-could-make"],
    ),
    (
        M::JudgeLifeLostIsThereToPay,
        &["601.2g", "702.51a"],
        &["a-two-coloured-creature-convokes-for-the-colour-only-a-life-payment-after-a-life-loss-could-make"],
    ),
    (
        M::JudgeATapToHelpLosesLife,
        &["601.2g", "702.51a"],
        &["a-creature-whose-mana-ability-loses-life-still-helps-beside-one-that-costs-life"],
    ),
];
pub const HOMES: &[(M, &str)] = &[
    (M::ConvokePerObject, "gx-core::control::cast::convoke"),
    (M::TapPaidGivenUpForMana, "gx-core::control::cast::convoke::spent"),
    (M::TapPayPipsWithoutTheRest, "gx-core::control::cast::convoke::split"),
    (M::TapPayPipsForThePoolFirst, "gx-core::control::cast::convoke::split"),
    (M::TapPayPipsKeptInDoubt, "gx-core::control::cast::convoke::split"),
    (M::JudgeLifeLostIsThereToPay, "gx-core::control::question"),
    (M::JudgeATapToHelpLosesLife, "gx-core::control::question"),
];
