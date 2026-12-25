// group: Sunburst + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::sunburst`: the wrong lowerings of sunburst (CR 702.44a), each
//! behind `toggle::on("name")` ([`toggle`] names it); debug builds only.

group! {
    Sunburst;
    /// The counters are +1/+1 counters on a permanent that is no creature too (wrong, CR 702.44a).
    AlwaysPlusOne,
    /// A counter for each mana spent, not for each colour (wrong, CR 702.44a).
    CountsMana,
}

/// The toggle name a wrong lowering or compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::AlwaysPlusOne => "sunburst-always-plus-one",
        M::CountsMana => "sunburst-counts-mana",
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::AlwaysPlusOne, &["702.44a"], &["a-real-sunburst-artifact-that-is-no-creature-gets-charge-counters"]),
    (M::CountsMana, &["702.44a"], &["a-real-sunburst-creature-gets-a-counter-for-each-colour-of-mana"]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AlwaysPlusOne, "gx-front::lower::mech::kw3::sunburst"),
    (M::CountsMana, "gx-front::lower::mech::kw3::sunburst"),
];
