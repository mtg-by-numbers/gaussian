// group: FamilyFilter + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::family_filter`: the engine points for the
//! keyword-family read of "a spell that has convoke" (CR 702.51a).

group! {
    FamilyFilter;
    /// A filter that asks for a keyword family reads no family: every object
    /// has none, so "a spell that has convoke" hears nothing (wrong, CR 702.51a).
    FamilyFilterReadsNothing,
    /// "Has convoke" asks whether creatures were tapped to pay for the spell
    /// and not whether the spell has convoke (wrong, CR 702.51a).
    FamilyFilterAsksIfConvoked,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FamilyFilterReadsNothing, "family-filter-reads-nothing"),
    (M::FamilyFilterAsksIfConvoked, "family-filter-asks-if-convoked"),
];

/// No mutation here is rule-wide: each applies to its scoped scenario.
pub const ALL: &[(M, &[&str])] = &[];

const STEMS: &[&str] = &["a-real-cast-trigger-hears-a-spell-that-has-convoke-however-it-is-paid"];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::FamilyFilterReadsNothing, &["702.51"], STEMS),
    (M::FamilyFilterAsksIfConvoked, &["702.51"], STEMS),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FamilyFilterReadsNothing, "gx-view::chars"),
    (M::FamilyFilterAsksIfConvoked, "gx-core::trigger::program"),
];
