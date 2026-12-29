// group: PaidEffect + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::paid_effect`: the engine points of an
//! effect that lasts until its controller pays for its end (CR 116.2c, 611.2a),
//! one-line wrong branches behind `gx_state::mutant::on("name")` in
//! `gx-core::control::special::end_effect`. Compiled in a debug build only.

group! {
    PaidEffect;
    /// Whoever controls the object the effect is on pays for its end, not the
    /// player whose effect it is (CR 116.2c, 611.2a).
    HolderEndsThePaidEffect,
    /// The object keeps the ability that made the effect (CR 613.1f).
    PaidEffectKeepsItsAbility,
    /// The effect ends for nothing (CR 116.2c).
    PaidEffectEndsUnpaid,
    /// The payment ends nothing (CR 611.2a).
    PaidEffectNeverEnds,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::HolderEndsThePaidEffect, "holder-ends-the-paid-effect"),
    (
        M::PaidEffectKeepsItsAbility,
        "paid-effect-keeps-its-ability",
    ),
    (M::PaidEffectEndsUnpaid, "paid-effect-ends-unpaid"),
    (M::PaidEffectNeverEnds, "paid-effect-never-ends"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::HolderEndsThePaidEffect,
        &["116.2c"],
        &["a-real-quick-leech-taken-by-another-player-is-paid-for-by-the-first"],
    ),
    (
        M::PaidEffectKeepsItsAbility,
        &["611.1"],
        &[
            "a-real-wing-leech-is-an-aura-until-it-is-paid-for",
            "a-real-moss-leech-regenerates-the-creature-it-is-on",
            "a-real-slime-with-the-ability-of-a-leech-becomes-an-aura",
        ],
    ),
    (
        M::PaidEffectEndsUnpaid,
        &["611.1"],
        &["a-real-wing-leech-is-an-aura-until-it-is-paid-for"],
    ),
    (
        M::PaidEffectNeverEnds,
        &["116.2c", "611.1"],
        &[
            "a-real-wing-leech-is-an-aura-until-it-is-paid-for",
            "a-real-dread-leech-ends-its-effect-in-response-to-a-spell-at-an-enchantment",
            "a-real-mind-leech-holds-a-creature-until-it-is-paid-for",
            "a-real-wing-leech-under-two-of-its-effects-is-paid-for-twice",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::HolderEndsThePaidEffect,
        "gx-core::control::special::end_effect",
    ),
    (
        M::PaidEffectKeepsItsAbility,
        "gx-core::control::special::end_effect",
    ),
    (
        M::PaidEffectEndsUnpaid,
        "gx-core::control::special::end_effect",
    ),
    (
        M::PaidEffectNeverEnds,
        "gx-core::control::special::end_effect",
    ),
];
