// group: HeldObject + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::held_object`: the wrong readings of the object a delayed
//! trigger keeps (CR 400.7j, 603.7c, 701.21a), branches in `gx-front` and `gx-compile` behind
//! `toggle::on("name")` ([`toggle`] names them).

group! {
    HeldObject;
    /// A delayed trigger that keeps several objects keeps the first one only (wrong, CR 603.7c).
    KeptSetFirstOnly,
    /// A creature its controller is told to sacrifice stays when another player than the ability's controller has it (wrong, CR 701.21a).
    SacrificeByYouOnly,
    /// A test in the delayed body asks the source, not the object the trigger keeps (wrong, CR 603.7c).
    KeptObjectIsTheSource,
    /// The source phases out, not the object the trigger keeps (wrong, CR 603.7c).
    KeptAttackerStaysPhasedIn,
    /// What a delayed return put onto the battlefield is read as the source (wrong, CR 400.7j).
    ReturnMadeTheSource,
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::KeptSetFirstOnly, &["603.7c"], &["a-real-delayed-destruction-takes-the-target-and-its-source"]),
    (M::SacrificeByYouOnly, &["701.21a"], &["a-real-delayed-sacrifice-is-made-by-the-creatures-new-controller"]),
    (M::KeptObjectIsTheSource, &["603.7c"], &["a-real-taken-creature-of-small-mana-value-is-sacrificed-later"]),
    (M::KeptAttackerStaysPhasedIn, &["603.7c"], &["a-real-attacker-phases-out-at-end-of-combat"]),
    (M::ReturnMadeTheSource, &["400.7j"], &["a-real-enchantment-returns-every-creature-with-haste-at-the-next-combat"]),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::KeptSetFirstOnly, "gx-compile::routine::delayed_trigger"),
    (M::SacrificeByYouOnly, "gx-compile::routine::sacrifice_special"),
    (M::KeptObjectIsTheSource, "gx-front::lower::lanes::held_ref"),
    (M::KeptAttackerStaysPhasedIn, "gx-front::lower::keyword_act"),
    (M::ReturnMadeTheSource, "gx-front::lower::lanes::held_ref"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle` or `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::KeptSetFirstOnly => "held-union-first-only",
        M::SacrificeByYouOnly => "held-sacrifice-by-you-only",
        M::KeptObjectIsTheSource => "held-object-is-the-source",
        M::KeptAttackerStaysPhasedIn => "held-phase-out-is-the-source",
        M::ReturnMadeTheSource => "held-return-made-the-source",
    }
}
