// group: DefenderToughness + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::defender_toughness`: wrong engines of
//! combat damage by toughness (CR 510.1c, 609.4, 611.3a) and of attacking
//! although the creature has defender (CR 702.3b, 611.2a). The first two are
//! one-line wrong branches in `gx-core::control::combat::damage` behind
//! `gx_state::mutant::on("name")` (`CoreEngine` turns the `POINTS` name on for
//! each engine call; a debug build only). The third is a wrong lowering behind
//! `toggle::on("name")` ([`toggle`] names it).

group! {
    DefenderToughness;
    /// A blocker assigns combat damage by its power, only an attacker by its
    /// toughness (wrong, CR 510.1a, 510.1c).
    ToughnessDamageBlockerByPower,
    /// The rule is read as a fact of the program, not of the live set: it holds
    /// after the source has left (wrong, CR 611.3a, 613.11).
    ToughnessDamageSticks,
    /// "May attack although it has defender" has no stated end instead of ending
    /// at the cleanup step (wrong, CR 611.2a, 514.2).
    IgnoreDefenderNeverEnds,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::ToughnessDamageBlockerByPower,
        "toughness-damage-blocker-by-power",
    ),
    (M::ToughnessDamageSticks, "toughness-damage-sticks"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle` (`None` for
/// an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::IgnoreDefenderNeverEnds => Some("ignore-defender-never-ends"),
        _ => None,
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ToughnessDamageBlockerByPower,
        &["510.1a"],
        &["a-creature-deals-combat-damage-by-its-toughness-while-the-rule-lasts"],
    ),
    (
        M::ToughnessDamageSticks,
        &["611.3a"],
        &["a-creature-deals-combat-damage-by-its-toughness-while-the-rule-lasts"],
    ),
    (
        M::IgnoreDefenderNeverEnds,
        &["702.3b"],
        &["a-real-creature-with-defender-attacks-for-the-turn-it-is-paid-for"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::ToughnessDamageBlockerByPower,
        "gx-core::control::combat::damage",
    ),
    (M::ToughnessDamageSticks, "gx-core::control::combat::damage"),
    (M::IgnoreDefenderNeverEnds, "gx-front::lower::effects"),
];
