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
    /// "With no abilities" reads the face alone, not a keyword or an ability an effect gave
    /// (wrong, CR 113.10, 613.1f).
    AbilitiesNowPrintedOnly,
    /// "With no abilities" reads what the face prints of an object that lost it all
    /// (wrong, CR 613.1f).
    AbilitiesNowKeepTheLost,
    /// The mana ability a basic land type gives is no ability (wrong, CR 305.6).
    AbilitiesNowLandTypeUnread,
    /// A filter that asks for a base power or toughness reads the size the object has now
    /// (wrong, CR 208.4b).
    BaseSizeIsTheSizeNow,
    /// The same reads what the copied face prints, whatever an effect set it to (wrong, CR 208.4b,
    /// 613.4b).
    BaseSizeKeptUnread,
    /// "With warp" is also true of a face with any other alternative cost that has a rider (wrong,
    /// CR 702.185a).
    AnyRiderReadsAsWarp,
    /// "With disturb" is also true of a face with any other cast from the graveyard (wrong,
    /// CR 702.146a).
    YardCostReadsAsDisturb,
    /// "Was cast for its warp cost" is true of a creature however it was cast (wrong, CR 702.185a).
    AnyCastReadsAsWarped,
    /// "With hexproof" is not true of a creature that has hexproof from a quality (wrong, CR 702.11d).
    AnyHexproofMissesHexproofFrom,
    /// "With modular" and the like is true of an object that lost its abilities (wrong, CR 613.1f).
    WordsOutlastLostAbilities,
    /// "With rampage" and the like reads what the face prints alone, not what an effect gave (wrong,
    /// CR 613.1f).
    GivenWordsUnread,
    /// "A spell with cascade" reads what the face prints alone, not what an ability gives the spells a
    /// player casts (wrong, CR 702.85a).
    GivenCascadeUnheard,
    /// Mana for "a spell that has freerunning" and the like pays for none (wrong, CR 106.6).
    ManaReadsNoKeywordWord,
    /// "With islandwalk" is true of no creature (wrong, CR 702.14a).
    LandwalkWordUnread,
    /// "With islandwalk" is true of a creature with any landwalk (wrong, CR 702.14a).
    AnyLandwalkIsIslandwalk,
    /// "Double-faced" is true of no object, so a put card that is double-faced is never offered
    /// to transform (wrong, CR 712.1).
    DoubleFacedUnread,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FamilyFilterReadsNothing, "family-filter-reads-nothing"),
    (
        M::FamilyFilterAsksIfConvoked,
        "family-filter-asks-if-convoked",
    ),
    (
        M::FamilyFilterFlashbackUnread,
        "family-filter-flashback-unread",
    ),
    (
        M::FamilyFilterFlashbackReadsOtherKeywords,
        "family-filter-flashback-reads-other-keywords",
    ),
    (M::GivenConvokeUnheard, "given-convoke-unheard"),
    (M::AbilitiesNowPrintedOnly, "abilities-now-printed-only"),
    (M::AbilitiesNowKeepTheLost, "abilities-now-keep-the-lost"),
    (
        M::AbilitiesNowLandTypeUnread,
        "abilities-now-land-type-unread",
    ),
    (M::BaseSizeIsTheSizeNow, "base-size-is-the-size-now"),
    (M::BaseSizeKeptUnread, "base-size-kept-unread"),
    (M::AnyRiderReadsAsWarp, "any-rider-reads-as-warp"),
    (M::YardCostReadsAsDisturb, "yard-cost-reads-as-disturb"),
    (M::AnyCastReadsAsWarped, "any-cast-reads-as-warped"),
    (
        M::AnyHexproofMissesHexproofFrom,
        "any-hexproof-misses-hexproof-from",
    ),
    (M::WordsOutlastLostAbilities, "words-outlast-lost-abilities"),
    (M::GivenWordsUnread, "given-words-unread"),
    (M::GivenCascadeUnheard, "given-cascade-unheard"),
    (M::ManaReadsNoKeywordWord, "mana-reads-no-keyword-word"),
    (M::LandwalkWordUnread, "landwalk-word-unread"),
    (M::AnyLandwalkIsIslandwalk, "any-landwalk-is-islandwalk"),
    (M::DoubleFacedUnread, "double-faced-unread"),
];

/// No mutation here is rule-wide: each applies to its scoped scenario.
pub const ALL: &[(M, &[&str])] = &[];

const SWEEP: &[&str] = &["a-real-exile-all-with-flashback-takes-only-flashback-cards"];

const STEMS: &[&str] = &["a-real-cast-trigger-hears-a-spell-that-has-convoke-however-it-is-paid"];

const BASE: &[&str] = &[
    "a-real-creature-draws-for-each-creature-whose-base-size-is-two",
    "a-real-creature-draws-when-one-with-power-above-its-base-deals-damage",
    "a-real-creature-gives-haste-to-an-entering-creature-of-base-power-one",
    "a-real-creature-that-was-not-cast-gives-a-counter-and-gains-haste",
];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::FamilyFilterReadsNothing, &["702.51"], STEMS),
    (M::FamilyFilterAsksIfConvoked, &["702.51"], STEMS),
    (M::FamilyFilterFlashbackUnread, &["702.1"], SWEEP),
    (
        M::FamilyFilterFlashbackReadsOtherKeywords,
        &["702.1"],
        SWEEP,
    ),
    (
        M::GivenConvokeUnheard,
        &["702.51"],
        &["a-spell-given-convoke-by-a-static-ability-has-convoke"],
    ),
    (
        M::AbilitiesNowPrintedOnly,
        &["122.1b"],
        &["a-real-enchantment-stops-counting-a-creature-that-gains-an-ability"],
    ),
    (
        M::AbilitiesNowKeepTheLost,
        &["613.1f", "702.84a", "702.146a"],
        &[
            "a-real-enchantment-counts-a-creature-that-lost-its-abilities",
            "a-real-instant-finds-no-disturb-on-a-creature-without-abilities",
            "a-real-creature-that-lost-unearth-stays-in-exile",
        ],
    ),
    (
        M::AbilitiesNowLandTypeUnread,
        &["305.6"],
        &["a-real-enchantment-does-not-count-a-land-creature-with-a-basic-type"],
    ),
    (M::BaseSizeIsTheSizeNow, &["208.4b"], BASE),
    (
        M::BaseSizeKeptUnread,
        &["208.4b"],
        &["a-real-creature-draws-for-each-creature-whose-base-size-is-two"],
    ),
    (
        M::AnyRiderReadsAsWarp,
        &["702.185a"],
        &["a-real-creature-puts-an-exiled-card-with-warp-on-the-bottom"],
    ),
    (M::YardCostReadsAsDisturb, &["702.146a"], DISTURB),
    (
        M::AnyCastReadsAsWarped,
        &["702.185a"],
        &["a-real-instant-gives-more-to-a-creature-cast-for-its-warp-cost"],
    ),
    (M::AnyHexproofMissesHexproofFrom, &["702.11d"], &["a-real-creature-is-bigger-for-each-listed-keyword-its-allies-have", "a-real-scout-finds-a-creature-card-with-hexproof-from-a-colour"]),
    (M::WordsOutlastLostAbilities, &["702.43a", "702.87a", "702.32a", "702.23a"], &["a-real-golem-counts-up-each-creature-that-has-modular-now", "a-real-guide-puts-level-counters-on-creatures-that-have-level-up", "a-real-artifact-puts-fade-counters-on-permanents-that-have-fading", "a-creature-that-prints-rampage-is-given-none-by-a-real-spell-until-it-has-lost-it"]),
    (M::WordsOutlastLostAbilities, &["702.14a"], &["a-real-creature-destroys-none-that-lost-islandwalk-in-response"]),
    (M::WordsOutlastLostAbilities, &["702.124n"], &["a-creature-that-lost-partner-is-no-bigger-for-it"]),
    (M::GivenWordsUnread, &["702.23a"], &["a-creature-is-given-rampage-once-by-two-real-spells"]),
    (M::GivenCascadeUnheard, &["702.85a"], &["a-spell-given-cascade-by-a-real-enchantment-is-one-with-cascade", "the-next-creature-spell-that-a-real-creature-gives-cascade-is-one-with-cascade", "a-real-spell-with-delirium-is-one-with-cascade"]),
    (M::LandwalkWordUnread, &["702.14a"], &["a-real-creature-lets-only-fliers-and-islandwalkers-attack", "a-real-creature-destroys-only-one-that-has-islandwalk-now"]),
    (M::AnyLandwalkIsIslandwalk, &["702.14a"], &["a-real-creature-lets-only-fliers-and-islandwalkers-attack", "a-real-creature-destroys-only-one-that-has-islandwalk-now"]),
    (M::ManaReadsNoKeywordWord, &["106.6"], &["mana-of-a-real-land-is-spent-on-a-spell-with-freerunning-or-an-assassin"]),
    (M::DoubleFacedUnread, &["712.1"], &["a-real-spy-puts-a-double-faced-equipment-and-transforms-it"]),
];

const DISTURB: &[&str] = &[
    "a-real-creature-finds-a-card-with-flashback-or-disturb",
    "a-real-creature-grows-when-a-card-with-disturb-is-discarded",
    "a-real-instant-exiles-a-creature-with-disturb",
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FamilyFilterReadsNothing, "gx-view::chars"),
    (M::FamilyFilterAsksIfConvoked, "gx-core::trigger::program"),
    (M::FamilyFilterFlashbackUnread, "gx-view::chars"),
    (M::FamilyFilterFlashbackReadsOtherKeywords, "gx-view::chars"),
    (M::GivenConvokeUnheard, "gx-core::trigger::program"),
    (M::AbilitiesNowPrintedOnly, "gx-view::chars"),
    (M::AbilitiesNowKeepTheLost, "gx-view::chars"),
    (M::AbilitiesNowLandTypeUnread, "gx-view::chars"),
    (M::BaseSizeIsTheSizeNow, "gx-view::chars"),
    (M::BaseSizeKeptUnread, "gx-view::chars"),
    (M::AnyRiderReadsAsWarp, "gx-view::chars"),
    (M::YardCostReadsAsDisturb, "gx-view::chars"),
    (M::AnyCastReadsAsWarped, "gx-core::facts"),
    (M::AnyHexproofMissesHexproofFrom, "gx-view::chars"),
    (M::WordsOutlastLostAbilities, "gx-view::chars"),
    (M::GivenWordsUnread, "gx-view::chars"),
    (M::GivenCascadeUnheard, "gx-core::trigger::program"),
    (M::ManaReadsNoKeywordWord, "gx-core::control::admit"),
    (M::DoubleFacedUnread, "gx-view::chars"),
];
