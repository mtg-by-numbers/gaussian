// group: Craft + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::craft`: wrong engines for craft (CR 702.167).

group! {
    Craft;
    /// Craft reads the battlefield only (CR 702.167a). Point `craft-yard-unread`.
    GraveyardUnread,
    /// Craft may take an opponent's permanent (CR 702.167a). Point `craft-opponents-permanents`.
    OpponentsPermanents,
    /// Craft has no sorcery limit (CR 602.5d). Front toggle `craft-any-time`.
    AnyTime,
    /// The back face knows nothing of what was exiled to craft it (CR 702.167c). Point `craft-materials-unlinked`.
    MaterialsUnlinked,
    /// Those cards stay linked to the card that waited in exile (CR 400.7). Point `craft-link-stays-in-exile`.
    LinkStaysInExile,
    /// Of a merged permanent exiled to pay a cost only one card is linked (CR 702.167c, 731.3c). Point
    /// `merged-cost-links-one-card`.
    MergedMaterialIsOneCard,
    /// Of the materials announced one is exiled (CR 601.2b). Point `x-craft-takes-one`.
    MaterialsAreOne,
    /// "With N or more" takes exactly N (CR 601.2b). Front toggle `craft-or-more-is-exact`.
    OrMoreIsExact,
    /// The power of the materials together is their number (CR 604.3a). Point `linked-power-counts-cards`.
    PowerCountsCards,
    /// The least number of objects a cost takes is counted beside mana that takes them (CR 118.3).
    /// Point `least-x-counted-twice`.
    LeastCountedTwice,
    /// A crafted permanent that becomes a copy was crafted with nothing (CR 702.167c). Point
    /// `copy-forgets-its-materials`.
    CopyForgetsMaterials,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::GraveyardUnread, "craft-yard-unread"),
    (M::OpponentsPermanents, "craft-opponents-permanents"),
    (M::MaterialsUnlinked, "craft-materials-unlinked"),
    (M::LinkStaysInExile, "craft-link-stays-in-exile"),
    (M::MergedMaterialIsOneCard, "merged-cost-links-one-card"),
    (M::MaterialsAreOne, "x-craft-takes-one"),
    (M::PowerCountsCards, "linked-power-counts-cards"),
    (M::LeastCountedTwice, "least-x-counted-twice"),
    (M::CopyForgetsMaterials, "copy-forgets-its-materials"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::AnyTime => Some("craft-any-time"),
        M::OrMoreIsExact => Some("craft-or-more-is-exact"),
        _ => None,
    }
}

/// No wrong engine here is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const DINOSAUR: &str = "a-real-dinosaur-has-the-power-of-all-that-was-exiled-to-craft-it";
const SKELETON: &str = "a-real-skeleton-has-the-size-and-the-keywords-of-what-was-exiled-to-craft-it";
const SPELLS: &str = "a-real-artifact-casts-one-of-the-spells-exiled-to-craft-it-at-random";

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GraveyardUnread,
        &["702.167a", "702.167b"],
        &["a-real-craft-takes-its-material-from-your-graveyard"],
    ),
    (
        M::OpponentsPermanents,
        &["702.167a", "702.167b"],
        &["a-real-craft-exiles-itself-and-an-artifact-you-control-and-returns-transformed"],
    ),
    (
        M::AnyTime,
        &["702.167a"],
        &["a-real-craft-is-not-offered-without-a-material-or-off-sorcery-timing"],
    ),
    (
        M::MaterialsUnlinked,
        &["702.167c"],
        &["a-real-golem-gains-the-mana-value-of-the-card-it-was-crafted-with-and-no-other"],
    ),
    (
        M::LinkStaysInExile,
        &["702.167c"],
        &["a-real-golem-returned-by-a-copy-of-its-craft-ability-knows-what-paid-for-it"],
    ),
    (
        M::MergedMaterialIsOneCard,
        &["702.167c", "731.3c"],
        &[
            "a-real-artifact-crafted-with-a-merged-creature-counts-every-card-of-it",
            "a-real-artifact-crafted-with-a-creature-merged-under-counts-every-card-of-it",
        ],
    ),
    (M::MaterialsAreOne, &["702.167a"], &[DINOSAUR, SPELLS]),
    (M::OrMoreIsExact, &["702.167a"], &[DINOSAUR, SPELLS]),
    (M::PowerCountsCards, &["702.167c"], &[DINOSAUR, SKELETON]),
    (
        M::CopyForgetsMaterials,
        &["702.167c"],
        &["a-real-dinosaur-that-becomes-a-copy-of-another-keeps-what-it-was-crafted-with"],
    ),
    (
        M::LeastCountedTwice,
        &["118.3"],
        &["a-real-craft-is-not-offered-when-its-only-dinosaur-is-exiled-for-its-mana",
            "a-real-ability-is-not-offered-when-its-only-card-is-exiled-for-its-mana"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::GraveyardUnread, "gx-core::control::activate::costs::yard"),
    (M::OpponentsPermanents, "gx-core::control::activate::costs::yard"),
    (M::AnyTime, "gx-front::lower::lanes::craft"),
    (M::MaterialsUnlinked, "gx-core::control::cast::cost_link"),
    (M::LinkStaysInExile, "gx-core::exec::library"),
    (M::MergedMaterialIsOneCard, "gx-core::control::cast::cost_link"),
    (M::MaterialsAreOne, "gx-core::control::activate::xcost"),
    (M::OrMoreIsExact, "gx-front::lower::lanes::craft"),
    (M::PowerCountsCards, "gx-view::chars::scope::count::amount"),
    (M::LeastCountedTwice, "gx-core::control::activate::xcost"),
    (M::CopyForgetsMaterials, "gx-view::ce::linked"),
];
