// group: CrRealKwC + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_real_kw_c`: a wrong engine of its own
//! for keyword ids that real compiled cards already show (#4823). Each is a
//! wrong compile behind `toggle::on("name")` ([`toggle`] names it), turned on
//! while the scenario's `oracle` card table is built. Compiled in a debug
//! build only.

group! {
    CrRealKwC;
    /// The shorthand "protection from each colour" leaves its last colour out
    /// (wrong, CR 702.16h).
    ProtectionEachDropsLast,
    /// The Army a body reads as "the Army you amassed" is set only when no
    /// choice was made (wrong, CR 701.47c).
    AmassedArmyUnsetWhenChosen,
    /// The boast cost reduction reaches every activated ability of its
    /// controller, not boast abilities alone (wrong, CR 702.142b).
    BoastCutAnyAbility,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[(M::BoastCutAnyAbility, "boast-cut-any-ability")];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ProtectionEachDropsLast,
        &["702.16h"],
        &["a-real-protection-from-each-colour-bars-every-colour-of-spell"],
    ),
    (
        M::AmassedArmyUnsetWhenChosen,
        &["701.47c"],
        &["a-real-equipment-attaches-to-the-chosen-army-it-amassed"],
    ),
    (
        M::BoastCutAnyAbility,
        &["702.142b"],
        &["a-real-boast-cost-reduction-leaves-other-abilities-alone"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ProtectionEachDropsLast, "gx-front::lower::mech"),
    (M::AmassedArmyUnsetWhenChosen, "gx-compile::routine::seam::amass"),
    (M::BoastCutAnyAbility, "gx-core::control::activate::costs::reduce"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` or
/// `gx_compile::toggle` (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::ProtectionEachDropsLast => Some("protection-each-drops-last"),
        M::AmassedArmyUnsetWhenChosen => Some("amassed-army-unset-when-chosen"),
        M::BoastCutAnyAbility => None,
    }
}
