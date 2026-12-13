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
    /// A max speed ability works only from the battlefield (CR 702.178b).
    MaxSpeedBattlefieldOnly,
    /// A player's own life loss raises their speed (CR 702.179d).
    SpeedUpOnOwnLifeLoss,
    /// Max speed starts at speed 3 (CR 702.179e).
    MaxSpeedAtThree,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EscalateFirstModePays, "escalate-first-mode-pays"),
    (M::BlessingToEverySeat, "blessing-to-every-seat"),
    (M::PrototypeOnlyPrototyped, "prototype-card-only-prototyped"),
    (M::ToxicPoisonToController, "toxic-poison-to-controller"),
    (M::GiftToFirstOpponent, "gift-to-first-opponent"),
    (M::MaxSpeedBattlefieldOnly, "max-speed-battlefield-only"),
    (M::SpeedUpOnOwnLifeLoss, "speed-up-on-own-life-loss"),
    (M::MaxSpeedAtThree, "max-speed-at-three"),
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
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EscalateFirstModePays, "gx-core::control::cast::modes"),
    (M::BlessingToEverySeat, "gx-core::exec::status"),
    (M::PrototypeOnlyPrototyped, "gx-core::control::cast::faces"),
    (M::ToxicPoisonToController, "gx-core::act::toxic"),
    (M::GiftToFirstOpponent, "gx-core::control::cast::gift"),
    (
        M::MaxSpeedBattlefieldOnly,
        "gx-core::control::activate::costs::requires",
    ),
    (M::SpeedUpOnOwnLifeLoss, "gx-core::trigger::inherent"),
    (M::MaxSpeedAtThree, "gx-view::ce::quiet"),
];
