// group: CrKeywords8 + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_keywords_8`: a wrong engine of its own
//! for the keywords built in #4858's eighth batch (frenzy). Each is a
//! wrong lowering behind `toggle::on("name")` ([`toggle`] names it); debug
//! builds only.

group! {
    CrKeywords8;
    /// Frenzy adds its number to toughness, not power (wrong, CR 702.68a).
    FrenzyToughness,
    /// Frenzy triggers on every attack, blocked or not (wrong, CR 702.68a).
    FrenzyOnAttack,
}

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::FrenzyToughness => Some("frenzy-toughness"),
        M::FrenzyOnAttack => Some("frenzy-on-attack"),
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FrenzyToughness,
        &["702.68a"],
        &["a-real-frenzy-creature-grows-only-when-not-blocked"],
    ),
    (
        M::FrenzyOnAttack,
        &["702.68a"],
        &["a-real-frenzy-creature-grows-only-when-not-blocked"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FrenzyToughness, "gx-front::lower::mech::kw3::frenzy"),
    (M::FrenzyOnAttack, "gx-front::lower::mech::kw3::frenzy"),
];
