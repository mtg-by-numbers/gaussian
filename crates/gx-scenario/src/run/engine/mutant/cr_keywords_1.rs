// group: CrKeywords1 + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_keywords_1`: a wrong engine of its own
//! for the keywords built in #4858 (extort, afflict, melee). Each is a wrong
//! lowering behind `toggle::on("name")` ([`toggle`] names it); debug builds only.

group! {
    CrKeywords1;
    /// Extort gains one life, whatever the total the opponents lost (wrong, CR
    /// 702.101a).
    ExtortGainIsOne,
    /// Afflict costs the defending player one life, whatever N (wrong, CR
    /// 702.130a).
    AfflictLossIgnoresN,
    /// Melee gives +1/+1 however many opponents were attacked (wrong, CR
    /// 702.121a).
    MeleeIgnoresOpponents,
}

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::ExtortGainIsOne => Some("extort-gains-one"),
        M::AfflictLossIgnoresN => Some("afflict-loses-one"),
        M::MeleeIgnoresOpponents => Some("melee-pumps-one"),
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ExtortGainIsOne,
        &["702.101a"],
        &["a-real-extort-permanent-drains-each-opponent-when-paid"],
    ),
    (
        M::AfflictLossIgnoresN,
        &["702.130a"],
        &["a-real-afflict-creature-costs-the-defender-life-when-blocked"],
    ),
    (
        M::MeleeIgnoresOpponents,
        &["702.121a"],
        &["a-real-melee-creature-grows-for-each-opponent-attacked"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ExtortGainIsOne, "gx-front::lower::mech::kw3::trig"),
    (M::AfflictLossIgnoresN, "gx-front::lower::mech::kw3::trig"),
    (M::MeleeIgnoresOpponents, "gx-front::lower::mech::kw3::trig"),
];
