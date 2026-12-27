// group: FamilyFilter + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::family_filter`: the engine points for the
//! keyword-family read of "a spell that has convoke" (CR 702.51a).

#![allow(clippy::enum_variant_names)]

group! {
    FamilyFilter;
    /// A filter that asks for a keyword family reads no family: every object
    /// has none, so "a spell that has convoke" hears nothing (wrong, CR 702.51a).
    FamilyFilterReadsNothing,
    /// "Has convoke" asks whether creatures were tapped to pay for the spell
    /// and not whether the spell has convoke (wrong, CR 702.51a).
    FamilyFilterAsksIfConvoked,
    /// "Has flashback" reads no flashback record: a card with it is not
    /// found in the graveyard (wrong, CR 702.34a).
    FamilyFilterFlashbackUnread,
    /// "Has flashback" is also true of a face with unearth, suspend or morph
    /// (wrong, CR 702.34a, 702.84a, 702.62a, 702.37a).
    FamilyFilterFlashbackReadsOtherKeywords,
    /// "Has convoke" reads the face alone, not what a static ability gives the spell
    /// (wrong, CR 702.51a, 611.3a).
    GivenConvokeUnheard,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FamilyFilterReadsNothing, "family-filter-reads-nothing"),
    (M::FamilyFilterAsksIfConvoked, "family-filter-asks-if-convoked"),
    (M::FamilyFilterFlashbackUnread, "family-filter-flashback-unread"),
    (
        M::FamilyFilterFlashbackReadsOtherKeywords,
        "family-filter-flashback-reads-other-keywords",
    ),
    (M::GivenConvokeUnheard, "given-convoke-unheard"),
];

/// No mutation here is rule-wide: each applies to its scoped scenario.
pub const ALL: &[(M, &[&str])] = &[];

const SWEEP: &[&str] = &["a-real-exile-all-with-flashback-takes-only-flashback-cards"];

const STEMS: &[&str] = &["a-real-cast-trigger-hears-a-spell-that-has-convoke-however-it-is-paid"];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::FamilyFilterReadsNothing, &["702.51"], STEMS),
    (M::FamilyFilterAsksIfConvoked, &["702.51"], STEMS),
    (M::FamilyFilterFlashbackUnread, &["702.1"], SWEEP),
    (M::FamilyFilterFlashbackReadsOtherKeywords, &["702.1"], SWEEP),
    (
        M::GivenConvokeUnheard,
        &["702.51"],
        &["a-spell-given-convoke-by-a-static-ability-has-convoke"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FamilyFilterReadsNothing, "gx-view::chars"),
    (M::FamilyFilterAsksIfConvoked, "gx-core::trigger::program"),
    (M::FamilyFilterFlashbackUnread, "gx-view::chars"),
    (M::FamilyFilterFlashbackReadsOtherKeywords, "gx-view::chars"),
    (M::GivenConvokeUnheard, "gx-core::trigger::program"),
];
