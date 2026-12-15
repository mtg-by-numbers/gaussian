// group: CrKeywords1 + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_keywords_1`: a wrong engine of its own
//! for the keywords built in #4858 (extort, afflict). Each is a wrong
//! lowering behind `toggle::on("name")` ([`toggle`] names it); debug builds only.

group! {
    CrKeywords1;
    /// Extort gains one life, whatever the total the opponents lost (wrong, CR
    /// 702.101a).
    ExtortGainIsOne,
    /// Afflict costs the defending player one life, whatever N (wrong, CR
    /// 702.130a).
    AfflictLossIgnoresN,
    /// Increment compares the mana spent with the toughness alone (wrong, CR
    /// 702.191a).
    IncrementToughnessOnly,
    /// Increment puts its counter on every cast, with no test of the mana
    /// spent (wrong, CR 702.191a, 603.4).
    IncrementIfDropped,
}

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::ExtortGainIsOne => Some("extort-gains-one"),
        M::AfflictLossIgnoresN => Some("afflict-loses-one"),
        M::IncrementToughnessOnly => Some("increment-toughness-only"),
        M::IncrementIfDropped => Some("increment-if-dropped"),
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
        M::IncrementToughnessOnly,
        &["702.191a"],
        &["a-real-increment-creature-grows-when-mana-spent-beats-power-or-toughness"],
    ),
    (
        M::IncrementIfDropped,
        &["702.191a"],
        &["a-real-increment-creature-grows-when-mana-spent-beats-power-or-toughness"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ExtortGainIsOne, "gx-front::lower::mech::kw3::trig"),
    (M::AfflictLossIgnoresN, "gx-front::lower::mech::kw3::trig"),
    (M::IncrementToughnessOnly, "gx-front::lower::mech::kw3::trig"),
    (M::IncrementIfDropped, "gx-front::lower::mech::kw3::trig"),
];
