// group: Cr702OwnD + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_702_own_d`: a wrong engine of its own
//! for ids whose only kill the ledger credited to a neighbour (#4806; one id
//! per kill, #3507). Each variant turns on an engine point that breaks the one
//! rule and nothing else the scenario cites. Compiled in a debug build only.

group! {
    Cr702OwnD;
    /// An escalate cost is paid for the first mode too (CR 702.120a).
    EscalateFirstModePays,
    /// Ascend gives the city's blessing to every seat (CR 702.131a).
    BlessingToEverySeat,
    /// A prototype card can only be cast prototyped (CR 702.160a).
    PrototypeOnlyPrototyped,
    /// Toxic poison goes to the creature's controller (CR 702.164c).
    ToxicPoisonToController,
    /// The gift goes to the first opponent, not the chosen one (CR 702.174a).
    GiftToFirstOpponent,
    /// A spell that has a target only with its gift promised is not offered (CR 702.174m).
    GiftListedAsDeclined,
    /// Such a spell offers no promise as well, and the cast is then taken back (CR 702.174m).
    DeclinedGiftDeadEnd,
    /// A promised gift's spell asks for the target of the text without it too (CR 702.174m).
    PromisedGiftKeepsDeclinedTarget,
    /// The one target of a declined gift spell is not taken for its last (CR 601.2c, 601.2h).
    DeclinedGiftTargetToCome,
    /// What only a promised target takes off is not looked at in the listing (CR 601.2c, 601.2f).
    PromisedReductionNotListed,
    /// Nor as the gift is asked about, so that declining it is offered (CR 601.2b, 601.2h).
    PromisedReductionNotAnnounced,
    /// A max speed ability works only from the battlefield (CR 702.178b).
    MaxSpeedBattlefieldOnly,
    /// A player's own life loss raises their speed (CR 702.179d).
    SpeedUpOnOwnLifeLoss,
    /// Max speed starts at speed 3 (CR 702.179e).
    MaxSpeedAtThree,
    /// A seat's speed designation is never written (CR 702.179f).
    SpeedDesignateIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EscalateFirstModePays, "escalate-first-mode-pays"),
    (M::BlessingToEverySeat, "blessing-to-every-seat"),
    (M::PrototypeOnlyPrototyped, "prototype-card-only-prototyped"),
    (M::ToxicPoisonToController, "toxic-poison-to-controller"),
    (M::GiftToFirstOpponent, "gift-to-first-opponent"),
    (M::GiftListedAsDeclined, "gift-listed-as-declined"),
    (M::DeclinedGiftDeadEnd, "declined-gift-dead-end-unchecked"),
    (M::PromisedGiftKeepsDeclinedTarget, "promised-gift-keeps-declined-target"),
    (M::DeclinedGiftTargetToCome, "declined-gift-target-still-to-come"),
    (M::PromisedReductionNotListed, "promised-target-reduction-not-listed"),
    (M::PromisedReductionNotAnnounced, "promised-target-reduction-not-announced"),
    (M::MaxSpeedBattlefieldOnly, "max-speed-battlefield-only"),
    (M::SpeedUpOnOwnLifeLoss, "speed-up-on-own-life-loss"),
    (M::MaxSpeedAtThree, "max-speed-at-three"),
    (M::SpeedDesignateIgnored, "speed-designate-ignored"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: the one CR id and the scenario stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EscalateFirstModePays,
        &["702.120a"],
        &["escalate-charges-per-extra-mode"],
    ),
    (
        M::BlessingToEverySeat,
        &["702.131a"],
        &["ascend-gives-the-blessing-at-ten-permanents"],
    ),
    (
        M::PrototypeOnlyPrototyped,
        &["702.160a"],
        &["a-prototype-card-may-be-cast-normally-or-prototyped"],
    ),
    (
        M::ToxicPoisonToController,
        &["702.164c"],
        &[
            "toxic-gives-poison-with-combat-damage-to-a-player",
            "two-toxic-instances-add-for-combat-damage",
        ],
    ),
    (
        M::GiftToFirstOpponent,
        &["702.174a"],
        &["a-real-gift-goes-to-the-opponent-the-caster-names"],
    ),
    (
        M::GiftListedAsDeclined,
        &["702.174m"],
        &[
            "a-real-gift-spell-with-no-target-unless-promised-has-to-be-promised",
            "a-real-gift-spell-without-a-target-in-either-text-is-not-cast",
        ],
    ),
    (
        M::DeclinedGiftDeadEnd,
        &["702.174m"],
        &[
            "a-real-gift-spell-with-no-target-unless-promised-has-to-be-promised",
            "a-real-gift-counterspell-counters-any-spell-only-when-promised",
        ],
    ),
    (
        M::DeclinedGiftTargetToCome,
        &["702.174m"],
        &["a-real-gift-spell-offers-only-targets-that-leave-it-payable"],
    ),
    (
        M::PromisedReductionNotListed,
        &["702.174m"],
        &["a-real-gift-spell-is-castable-when-only-the-promised-target-makes-it-cheap-enough","a-real-gift-spell-with-given-flashback-counts-its-promised-target"],
    ),
    (
        M::PromisedReductionNotAnnounced,
        &["702.174m"],
        &["a-real-gift-spell-is-castable-when-only-the-promised-target-makes-it-cheap-enough","a-real-gift-spell-with-given-flashback-counts-its-promised-target"],
    ),
    (
        M::PromisedGiftKeepsDeclinedTarget,
        &["702.174m"],
        &["a-real-gift-spell-asks-for-the-target-of-the-text-that-was-chosen"],
    ),
    (
        M::MaxSpeedBattlefieldOnly,
        &["702.178b"],
        &["a-real-max-speed-activates-on-battlefield-and-from-graveyard"],
    ),
    (
        M::SpeedUpOnOwnLifeLoss,
        &["702.179d"],
        &["a-players-own-life-loss-does-not-raise-their-speed"],
    ),
    (
        M::MaxSpeedAtThree,
        &["702.179e"],
        &["a-real-start-your-engines-permanent-reaches-max-speed-for-static-and-trigger"],
    ),
    (
        M::SpeedDesignateIgnored,
        &["702.179f"],
        &["a-real-return-henge-speed-reduces-a-leading-controller-by-one"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EscalateFirstModePays, "gx-core::control::cast::modes"),
    (M::BlessingToEverySeat, "gx-core::exec::status"),
    (M::PrototypeOnlyPrototyped, "gx-core::control::cast::faces"),
    (M::ToxicPoisonToController, "gx-core::act::toxic"),
    (M::GiftToFirstOpponent, "gx-core::control::cast::gift"),
    (M::GiftListedAsDeclined, "gx-core::control::cast::candidates"),
    (M::DeclinedGiftDeadEnd, "gx-core::control::cast::gift"),
    (M::PromisedGiftKeepsDeclinedTarget, "gx-core::control::cast::announce"),
    (M::DeclinedGiftTargetToCome, "gx-core::control::cast::announce"),
    (M::PromisedReductionNotListed, "gx-core::control::cast::costmods::eased"),
    (M::PromisedReductionNotAnnounced, "gx-core::control::cast::gift"),
    (
        M::MaxSpeedBattlefieldOnly,
        "gx-core::control::activate::costs::requires",
    ),
    (M::SpeedUpOnOwnLifeLoss, "gx-core::trigger::inherent"),
    (M::MaxSpeedAtThree, "gx-view::ce::quiet"),
    (M::SpeedDesignateIgnored, "gx-core::exec::status"),
];
