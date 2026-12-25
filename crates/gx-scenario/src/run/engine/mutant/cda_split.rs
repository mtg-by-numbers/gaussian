// group: CdaSplit + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cda_split`: wrong engines of a counted size that
//! keeps a printed part: the fixed part beside the `*` and a side the ability does not
//! define (CR 208.2a, 604.3a, 613.4a). The first two are wrong lowerings behind
//! `toggle::on("name")` ([`toggle`] names them); the third is a wrong branch in
//! `gx-view::chars::scope` behind `gx_state::mutant::on("name")`.

group! {
    CdaSplit;
    /// The fixed part printed beside the `*` is dropped, so `*+1` counts as `*` (wrong,
    /// CR 208.2a).
    PrintedOffsetDropped,
    /// An `N/*` card's counted toughness is added to power instead (wrong, CR 208.2a,
    /// 604.3).
    ToughnessCountSetsPower,
    /// The different card types among the graveyard cards count as the cards (wrong,
    /// CR 205.2a, 604.3).
    DistinctTypesCountsCards,
    /// A counted-size CDA applies only on the battlefield, leaving off-battlefield
    /// cards at their printed `*` base of 0 (wrong, CR 604.3).
    CdaCountBattlefieldOnlyZone,
    /// Distinct basic land types, colours or names count every matching object
    /// instead of distinct values (wrong, CR 201.2, 305.6, 604.3).
    CdaDistinctCountsObjects,
    /// Mana-symbol CDA counts count matching permanents/cards with symbols
    /// instead of the total mana symbols (wrong, CR 700.5, 604.3).
    CdaSymbolsCountPermanents,
    /// Greatest-mana-value CDA counts sum mana values instead of taking the
    /// maximum (wrong, CR 202.3, 604.3).
    CdaMaxMvIsSum,
    /// An all-hands CDA counts only its controller's hand instead of every
    /// living player's hand (wrong, CR 402.1, 604.3).
    CdaAllHandsReadsControllerOnly,
    /// An exile CDA count ignores the owner relation and counts every player's
    /// exiled cards (wrong, CR 406.1, 604.3).
    CdaExileIgnoresOwner,
    /// A conjunction-of-types CDA ("artifact creatures") matches any listed
    /// type instead of requiring all of them (wrong, CR 205.2a, 604.3).
    CdaAllTypesUsesAny,
    /// A negated-supertype CDA ("nonbasic lands") ignores the excluded
    /// supertype and counts basic lands too (wrong, CR 205.4, 604.3).
    CdaNonbasicCountsBasic,
    /// A negated-subtype CDA ("non-Wall creatures") ignores the excluded
    /// subtype and counts Walls too (wrong, CR 205.3m, 604.3).
    CdaNotSubtypeIgnored,
    /// A named-creature CDA counts every matching creature regardless of name
    /// (wrong, CR 201.2, 604.3).
    CdaNamedCountsAll,
    /// A chosen-colour CDA counts matching permanents of every colour (wrong,
    /// CR 105.3, 607.2d, 604.3).
    CdaChosenColourIgnored,
    /// A sum of two subtype counts deduplicates a permanent with both subtypes
    /// instead of counting it twice (wrong, CR 107.1a, 205.3m, 604.3).
    CdaSubtypesSumDedups,
    /// A counted P/T part counting face-down permanents ignores the face-down
    /// test and counts face-up permanents too (wrong, CR 708.2, 604.3).
    CountFaceDownIgnored,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DistinctTypesCountsCards, "cda-distinct-types-counts-cards"),
    (M::CdaCountBattlefieldOnlyZone, "cda-count-battlefield-only-zone"),
    (M::CdaDistinctCountsObjects, "cda-distinct-counts-objects"),
    (M::CdaSymbolsCountPermanents, "cda-symbols-count-permanents"),
    (M::CdaMaxMvIsSum, "cda-max-mv-is-sum"),
    (
        M::CdaAllHandsReadsControllerOnly,
        "cda-all-hands-reads-controller-only",
    ),
    (M::CdaExileIgnoresOwner, "cda-exile-ignores-owner"),
    (M::CdaAllTypesUsesAny, "cda-all-types-uses-any"),
    (M::CdaNonbasicCountsBasic, "cda-nonbasic-counts-basic"),
    (M::CdaNotSubtypeIgnored, "cda-not-subtype-ignored"),
    (M::CdaNamedCountsAll, "cda-named-counts-all"),
    (M::CdaChosenColourIgnored, "cda-chosen-colour-ignored"),
    (M::CdaSubtypesSumDedups, "cda-subtypes-sum-dedups"),
    (M::CountFaceDownIgnored, "count-face-down-ignored"),
];

/// The toggle name a wrong lowering turns on (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::PrintedOffsetDropped => Some("cda-printed-offset-dropped"),
        M::ToughnessCountSetsPower => Some("cda-toughness-count-sets-power"),
        M::DistinctTypesCountsCards
        | M::CdaCountBattlefieldOnlyZone
        | M::CdaDistinctCountsObjects
        | M::CdaSymbolsCountPermanents
        | M::CdaMaxMvIsSum
        | M::CdaAllHandsReadsControllerOnly
        | M::CdaExileIgnoresOwner
        | M::CdaAllTypesUsesAny
        | M::CdaNonbasicCountsBasic
        | M::CdaNotSubtypeIgnored
        | M::CdaNamedCountsAll
        | M::CdaChosenColourIgnored
        | M::CdaSubtypesSumDedups
        | M::CountFaceDownIgnored => None,
    }
}

/// No wrong engine is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PrintedOffsetDropped,
        &["604.3a"],
        &[
            "a-counted-power-cda-adds-to-the-printed-fixed-part",
            "a-real-creature-defines-pt-by-cards-owned-in-exile",
            "a-real-creature-defines-pt-by-soldiers-and-warriors-with-offset",
        ],
    ),
    (
        M::ToughnessCountSetsPower,
        &["604.3a"],
        &["a-counted-toughness-cda-keeps-the-printed-power"],
    ),
    (
        M::DistinctTypesCountsCards,
        &["604.3a"],
        &["a-card-types-cda-counts-types-and-adds-to-toughness"],
    ),
    (
        M::CdaCountBattlefieldOnlyZone,
        &["604.3a"],
        &[
            "a-real-domain-creature-scales-base-pt-by-twice-distinct-basic-land-types",
            "a-real-creature-defines-pt-by-distinct-land-names-in-all-zones",
            "a-real-creature-defines-power-by-distinct-colours-among-permanents",
            "a-real-devotion-creature-defines-power-by-green-mana-symbols",
            "a-real-chroma-creature-defines-pt-by-black-mana-symbols-in-graveyard",
            "a-real-creature-defines-power-by-greatest-mana-value-among-creatures",
            "a-real-creature-defines-pt-by-all-players-hands",
            "a-real-creature-defines-pt-by-cards-owned-in-exile",
            "a-real-creature-defines-power-by-instants-and-sorceries-in-exile-and-graveyard",
            "a-real-creature-defines-power-by-artifact-creatures-you-control",
            "a-real-creature-defines-power-by-opponents-nonbasic-lands",
            "a-real-creature-defines-pt-by-non-wall-creatures-you-control",
            "a-real-creature-defines-pt-by-creatures-sharing-its-name",
            "a-real-creature-defines-pt-by-forests-plus-treefolk-counting-both",
            "a-real-creature-defines-power-and-toughness-by-separate-colour-counts",
            "a-real-creature-defines-pt-by-soldiers-and-warriors-with-offset",
        ],
    ),
    (
        M::CdaDistinctCountsObjects,
        &["604.3a"],
        &[
            "a-real-domain-creature-scales-base-pt-by-twice-distinct-basic-land-types",
            "a-real-creature-defines-pt-by-distinct-land-names-in-all-zones",
            "a-real-creature-defines-power-by-distinct-colours-among-permanents",
        ],
    ),
    (
        M::CdaSymbolsCountPermanents,
        &["604.3a"],
        &[
            "a-real-devotion-creature-defines-power-by-green-mana-symbols",
            "a-real-chroma-creature-defines-pt-by-black-mana-symbols-in-graveyard",
        ],
    ),
    (
        M::CdaMaxMvIsSum,
        &["604.3a"],
        &["a-real-creature-defines-power-by-greatest-mana-value-among-creatures"],
    ),
    (
        M::CdaAllHandsReadsControllerOnly,
        &["604.3a"],
        &["a-real-creature-defines-pt-by-all-players-hands"],
    ),
    (
        M::CdaExileIgnoresOwner,
        &["604.3a"],
        &[
            "a-real-creature-defines-pt-by-cards-owned-in-exile",
            "a-real-creature-defines-power-by-instants-and-sorceries-in-exile-and-graveyard",
        ],
    ),
    (
        M::CdaAllTypesUsesAny,
        &["604.3a"],
        &["a-real-creature-defines-power-by-artifact-creatures-you-control"],
    ),
    (
        M::CdaNonbasicCountsBasic,
        &["604.3a"],
        &["a-real-creature-defines-power-by-opponents-nonbasic-lands"],
    ),
    (
        M::CdaNotSubtypeIgnored,
        &["604.3a"],
        &["a-real-creature-defines-pt-by-non-wall-creatures-you-control"],
    ),
    (
        M::CdaNamedCountsAll,
        &["604.3a"],
        &["a-real-creature-defines-pt-by-creatures-sharing-its-name"],
    ),
    (
        M::CdaChosenColourIgnored,
        &["604.3a"],
        &["a-real-creature-defines-pt-by-opponents-permanents-of-chosen-color"],
    ),
    (
        M::CdaSubtypesSumDedups,
        &["604.3a"],
        &["a-real-creature-defines-pt-by-forests-plus-treefolk-counting-both"],
    ),
    (
        M::CountFaceDownIgnored,
        &["708.2"],
        &["a-real-creature-gets-two-two-for-each-face-down-creature-on-battlefield"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PrintedOffsetDropped, "gx-front::lower::cda"),
    (M::ToughnessCountSetsPower, "gx-compile::cda"),
    (M::DistinctTypesCountsCards, "gx-view::chars::scope"),
    (M::CdaCountBattlefieldOnlyZone, "gx-view::chars::scope"),
    (M::CdaDistinctCountsObjects, "gx-view::chars::scope"),
    (M::CdaSymbolsCountPermanents, "gx-view::chars::scope"),
    (M::CdaMaxMvIsSum, "gx-view::chars::scope"),
    (M::CdaAllHandsReadsControllerOnly, "gx-view::chars::scope"),
    (M::CdaExileIgnoresOwner, "gx-view::chars::scope"),
    (M::CdaAllTypesUsesAny, "gx-view::chars::scope"),
    (M::CdaNonbasicCountsBasic, "gx-view::chars::scope"),
    (M::CdaNotSubtypeIgnored, "gx-view::chars::scope"),
    (M::CdaNamedCountsAll, "gx-view::chars::scope"),
    (M::CdaChosenColourIgnored, "gx-view::chars::scope"),
    (M::CdaSubtypesSumDedups, "gx-view::chars::scope"),
    (M::CountFaceDownIgnored, "gx-view::chars::scope"),
];
