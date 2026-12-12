// group: CrCompileFirstAttack + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_first_attack`: the wrong
//! compiles of "the first time this creature attacks each turn" (CR 603.2,
//! 508.1), each a `toggle::on("name")` branch in `gx-compile::layout::nth`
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
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FirstAttackIsOnceEachTurn, "gx-compile::layout::nth"),
    (M::FirstAttackCountsEveryAttack, "gx-compile::layout::nth"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::FirstAttackIsOnceEachTurn => "first-attack-is-once-each-turn",
        M::FirstAttackCountsEveryAttack => "first-attack-counts-every-attack",
    }
}
