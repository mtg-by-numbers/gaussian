//! `gx-scenario::run::engine::mutant::cr_compile_c`: lane C's wrong compiles, the wrong
//! engines that break the producer itself (docs/hld/16-scenarios.md, "Oracle
//! faces"). A variant is a one-line wrong branch in `gx-front` or
//! `gx-compile` behind `toggle::on("name")`, turned on while the scenario's
//! `oracle` card table is built ([`toggle`] names it). To add one: add the
//! variant to `group!`, a `toggle` arm, a `SCOPED` row (CR ids, the scenario
//! stems that must fail on it) and a `HOMES` row, and the toggle call site.

group! {
    CrCompileC;
    /// A basic land type's intrinsic mana ability counts as printed text for
    /// colour identity: a Forest has identity G (wrong, CR 903.4c).
    ReminderManaAbilityCounts,
}

/// No wrong compile is rule-wide: each is claim-scoped to the scenarios that
/// read the card text it breaks.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ReminderManaAbilityCounts,
    &["903.4c"],
    &["a-basic-land-types-reminder-text-gives-no-identity"],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::ReminderManaAbilityCounts, "gx-compile::layout")];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ReminderManaAbilityCounts => "reminder-mana-ability-counts",
    }
}
