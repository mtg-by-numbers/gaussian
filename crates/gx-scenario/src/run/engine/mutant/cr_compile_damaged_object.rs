// group: CrCompileDamagedObject + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_damaged_object`: wrong compiles
//! of a damage trigger's "that creature" and "that player" (CR 603.2, 120.3,
//! 104.3e). A variant is a one-line wrong branch behind `toggle::on("name")`,
//! turned on while the scenario's `oracle` card table is built ([`toggle`] names it).

group! {
    CrCompileDamagedObject;
    /// "That creature", the one dealt the damage, is read as the source of the
    /// damage (wrong, CR 603.2, 120.3).
    DamagedObjectAsSource,
    /// "That player loses the game" makes the ability's controller lose
    /// (wrong, CR 104.3e, 603.2).
    ThatPlayerLosesAsYou,
    /// "The other creature" may be the creature that dealt the damage (wrong,
    /// CR 608.2c).
    OtherCreatureAsThat,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DamagedObjectAsSource,
        &["608.2h"],
        &[
            "a-real-damage-trigger-does-nothing-to-a-creature-that-left",
            "a-real-first-strike-damage-trigger-destroys-the-creature-that-was-hit",
            "a-real-damage-trigger-costs-the-damaged-creatures-controller-life",
            "a-real-damage-trigger-destroys-the-planeswalker-that-was-hit",
            "a-real-aura-takes-the-creature-its-creature-damaged",
            "a-real-damage-trigger-asks-the-damaged-creatures-controller-to-pay",
        ],
    ),
    (
        M::ThatPlayerLosesAsYou,
        &["104.5"],
        &[
            "a-real-damage-trigger-makes-the-player-it-hit-lose",
            "a-real-ability-makes-a-target-player-lose",
        ],
    ),
    (
        M::OtherCreatureAsThat,
        &["608.2h"],
        &[
            "a-real-aura-spares-its-creature-that-damaged-itself",
            "a-real-aura-takes-no-creature-that-damaged-itself",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DamagedObjectAsSource, "gx-front::lower::dmgtrig"),
    (M::ThatPlayerLosesAsYou, "gx-compile::routine::m1p_fight"),
    (M::OtherCreatureAsThat, "gx-front::lower::misread"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` or `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::DamagedObjectAsSource => "damaged-object-as-source",
        M::ThatPlayerLosesAsYou => "that-player-loses-as-you",
        M::OtherCreatureAsThat => "other-creature-as-that",
    }
}
