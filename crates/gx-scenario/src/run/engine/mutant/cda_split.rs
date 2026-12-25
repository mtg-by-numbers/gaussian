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
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DistinctTypesCountsCards, "cda-distinct-types-counts-cards"),
    (M::CdaCountBattlefieldOnlyZone, "cda-count-battlefield-only-zone"),
    (M::CdaDistinctCountsObjects, "cda-distinct-counts-objects"),
    (M::CdaSymbolsCountPermanents, "cda-symbols-count-permanents"),
    (M::CdaMaxMvIsSum, "cda-max-mv-is-sum"),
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
        | M::CdaMaxMvIsSum => None,
    }
}

/// No wrong engine is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PrintedOffsetDropped,
        &["604.3a"],
        &["a-counted-power-cda-adds-to-the-printed-fixed-part"],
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
];
