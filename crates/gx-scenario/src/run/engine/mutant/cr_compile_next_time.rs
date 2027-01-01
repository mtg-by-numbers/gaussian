// group: CrCompileNextTime + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_next_time`: wrong compiles of the
//! next damage of one source (CR 614.9, 615.5). A variant is a one-line wrong branch behind
//! `toggle::on("name")` ([`toggle`] names it).

group! {
    CrCompileNextTime;
    /// The damage is prevented and no life is gained (wrong, CR 615.5).
    NextTimeForgetsRider,
    /// "This combat" is this turn (wrong, CR 615.5).
    CombatEffectLastsTheTurn,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::NextTimeForgetsRider,
        &["615.5"],
        &[
            "a-real-spell-gains-the-life-of-the-next-damage-of-a-chosen-source",
            "a-real-ability-gains-the-life-of-the-next-damage-of-a-chosen-source",
        ],
    ),
    (
        M::CombatEffectLastsTheTurn,
        &["615.5"],
        &["a-real-knights-effect-ends-with-the-combat-it-was-made-in"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::NextTimeForgetsRider, "gx-compile::routine::shield"),
    (M::CombatEffectLastsTheTurn, "gx-compile::routine::made"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` or `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::NextTimeForgetsRider => "next-time-forgets-rider",
        M::CombatEffectLastsTheTurn => "next-time-outlasts-the-combat",
    }
}
