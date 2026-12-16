// group: CrCompileUnblocked + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_unblocked`: the wrong compile of
//! "whenever this creature attacks and isn't blocked" (CR 508.3f, 509.3g). A
//! variant is a one-line wrong branch in `gx-compile` behind
//! `toggle::on("name")`, turned on while the scenario's `oracle` card table is
//! built ([`toggle`] names it).

group! {
    CrCompileUnblocked;
    /// "Attacks and isn't blocked" waits for the attack, not for the
    /// declaration of blockers, so a blocked attacker triggers too (wrong,
    /// CR 508.3f, 509.3g).
    AttacksUnblockedAsAttack,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::AttacksUnblockedAsAttack,
    &["508.3f", "509.3g"],
    &[
        "a-blocked-attacker-with-the-real-word-never-triggers",
        "a-real-unblocked-attack-on-you-that-is-blocked-does-not-trigger",
    ],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::AttacksUnblockedAsAttack, "gx-compile::layout::trigger")];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::AttacksUnblockedAsAttack => "attacks-unblocked-as-attack",
    }
}
