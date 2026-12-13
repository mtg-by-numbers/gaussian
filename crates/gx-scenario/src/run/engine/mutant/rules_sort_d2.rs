// group: RulesSortD2 + SCOPED
//! `gx-scenario::run::engine::mutant::rules_sort_d2`: wrong engines for the
//! ids of CR 601 to 616 proved on made-up cards (#4859, batch 4). Each is
//! built into the made-up card's program, so a normal build pays nothing for
//! it. Compiled in a debug build only.

group! {
    RulesSortD2;
    /// A phase-out "until" trigger skips its still-here test, so it phases
    /// its target out although its source left after it triggered (wrong,
    /// CR 610.4c). The activated form keeps its test.
    PhaseTriggerGuardDropped,
}

/// No wrong engine here is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::PhaseTriggerGuardDropped,
    &["610.4c"],
    &["a-phase-out-trigger-does-nothing-if-its-source-left-first"],
)];
