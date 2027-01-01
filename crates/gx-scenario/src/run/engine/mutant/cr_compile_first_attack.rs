// group: CrCompileFirstAttack + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_first_attack`: the wrong
//! compiles of "the first time this creature attacks each turn" (CR 603.2,
//! 508.1) and of the ability and the card a trigger is of (CR 603.7h, 400.7e), each a `toggle::on("name")` branch in the module of `HOMES`
//! ([`toggle`] names it), turned on while the scenario's `oracle` card table
//! is built.

group! {
    CrCompileFirstAttack;
    /// The first attack is "this triggers only once each turn": an attack that
    /// did not trigger (the defender had not the most life) leaves the next
    /// one the first (wrong, CR 603.2, 603.2h).
    FirstAttackIsOnceEachTurn,
    /// The row counts no attacks: every declared attack of the creature
    /// triggers, in the second combat of a turn too (wrong, CR 603.2, 508.1).
    FirstAttackCountsEveryAttack,
    /// "The first time a player loses life this turn" is "this triggers only
    /// once each turn": a loss before the source arrived leaves the next one
    /// the first (wrong, CR 603.2, against 603.2h).
    LifeLossIsOnceEachTurn,
    /// "The first time you create tokens each turn" is "this triggers only once
    /// each turn": a creation before the source arrived leaves the next one the
    /// first (wrong, CR 603.2, against 603.2h).
    TokenCreatedIsOnceEachTurn,
    /// "One or more cards for the first time each turn" is "this triggers only once each turn": a
    /// discard before the source arrived leaves the next one the first (wrong, CR 603.2, against 603.2h).
    BatchIsOnceEachTurn,
    /// "Whenever you cast or copy" counts its resolutions apart for each of its events (wrong, CR 603.7h).
    EachEventCountsItsResolutions,
    /// "Another creature card" on a trigger of a permanent that leaves offers the card it became (wrong,
    /// CR 400.7e).
    OwnCardIsAnother,
    /// "You may return it at the beginning of the next end step" is asked as the first ability resolves
    /// (wrong, CR 603.7c).
    DelayedMayAskedNow,
    /// "The first time it becomes a target each turn" is "this triggers only once each turn": a target it
    /// was before it had the ability leaves the next one the first (wrong, CR 603.2, against 603.2h).
    TargetIsOnceEachTurn,
    /// "If it's the first time that creature has become tapped this turn" is "this triggers only once each
    /// turn", so a second creature is not heard (wrong, CR 603.2, against 603.2h).
    TapIsOnceEachTurn,
    /// "The first creature spell you cast each turn" as though it had flash is any of them (wrong, CR 601.3e).
    FirstFlashIsEverySpell,
    /// It is the first one only while no spell of any kind was cast (wrong, CR 601.3e, 601.2i).
    FirstFlashCountsEverySpell,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FirstAttackIsOnceEachTurn,
        &["603.2h"],
        &["a-first-attack-at-a-player-without-the-most-life-uses-the-first-time"],
    ),
    (
        M::FirstAttackCountsEveryAttack,
        &["603.2h"],
        &["a-real-first-attack-each-turn-triggers-in-one-combat-only"],
    ),
    (
        M::LifeLossIsOnceEachTurn,
        &["603.2h"],
        &["a-life-loss-before-the-source-arrived-is-not-the-first-of-the-turn"],
    ),
    (
        M::TokenCreatedIsOnceEachTurn,
        &["603.2h"],
        &["a-real-first-token-creation-counts-turn-tally"],
    ),
    (
        M::BatchIsOnceEachTurn,
        &["701.16a"],
        &["a-real-creature-that-came-after-the-first-investigation-hears-no-other"],
    ),
    (
        M::BatchIsOnceEachTurn,
        &["701.9a"],
        &["a-real-first-discard-of-the-turn-may-come-before-the-trigger-was-there"],
    ),
    (
        M::BatchIsOnceEachTurn,
        &["702.29c"],
        &["a-real-creature-that-comes-after-the-first-cycled-card-waits-for-the-next-turn"],
    ),
    (
        M::EachEventCountsItsResolutions,
        &["603.7h"],
        &["the-resolutions-of-a-cast-or-copy-trigger-are-counted-together"],
    ),
    (
        M::OwnCardIsAnother,
        &["400.7e"],
        &[
            "a-creature-that-returns-another-creature-card-as-it-leaves-is-not-that-card",
            "a-real-dead-creature-exiles-another-card-and-counts-its-types",
        ],
    ),
    (
        M::DelayedMayAskedNow,
        &["603.7c"],
        &["a-return-at-the-next-end-step-that-may-happen-is-asked-for-then"],
    ),
    (
        M::TargetIsOnceEachTurn,
        &["601.2c"],
        &["a-permanent-that-was-a-target-before-it-had-the-ability-is-no-first-time-target"],
    ),
    (
        M::TapIsOnceEachTurn,
        &["701.26a"],
        &["a-real-creature-untaps-the-first-time-it-becomes-tapped-in-a-turn"],
    ),
    (
        M::FirstFlashIsEverySpell,
        &["601.3e"],
        &[
            "a-real-rogue-lets-the-first-creature-spell-of-each-turn-be-cast-in-combat",
            "a-real-wizards-first-creature-spell-comes-after-another-spell",
            "a-real-creature-spell-that-was-countered-was-the-first-of-the-turn",
            "a-real-wizard-that-was-the-first-creature-spell-of-its-turn-helps-from-the-next-turn",
        ],
    ),
    (
        M::FirstFlashCountsEverySpell,
        &["601.3e"],
        &["a-real-wizards-first-creature-spell-comes-after-another-spell"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FirstAttackIsOnceEachTurn, "gx-compile::layout::nth"),
    (M::FirstAttackCountsEveryAttack, "gx-compile::layout::nth"),
    (M::LifeLossIsOnceEachTurn, "gx-compile::layout::nth"),
    (M::TokenCreatedIsOnceEachTurn, "gx-compile::layout::nth"),
    (M::BatchIsOnceEachTurn, "gx-compile::layout::nth"),
    (
        M::EachEventCountsItsResolutions,
        "gx-compile::routine::resolved",
    ),
    (M::OwnCardIsAnother, "gx-front::lower::ability"),
    (M::DelayedMayAskedNow, "gx-front::lower::lanes::m1p_delayed"),
    (M::TargetIsOnceEachTurn, "gx-compile::layout::nth"),
    (M::TapIsOnceEachTurn, "gx-compile::layout::nth"),
    (M::FirstFlashIsEverySpell, "gx-compile::player_rule"),
    (M::FirstFlashCountsEverySpell, "gx-compile::player_rule"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::FirstAttackIsOnceEachTurn => "first-attack-is-once-each-turn",
        M::FirstAttackCountsEveryAttack => "first-attack-counts-every-attack",
        M::LifeLossIsOnceEachTurn => "first-life-loss-is-once-each-turn",
        M::TokenCreatedIsOnceEachTurn => "first-token-created-is-once-each-turn",
        M::BatchIsOnceEachTurn => "first-batch-is-once-each-turn",
        M::EachEventCountsItsResolutions => "each-event-counts-its-resolutions",
        M::OwnCardIsAnother => "own-card-is-another",
        M::DelayedMayAskedNow => "delayed-may-asked-now",
        M::TargetIsOnceEachTurn => "first-target-is-once-each-turn",
        M::TapIsOnceEachTurn => "first-tap-is-once-each-turn",
        M::FirstFlashIsEverySpell => "first-flash-is-every-spell",
        M::FirstFlashCountsEverySpell => "first-flash-counts-every-spell",
    }
}
