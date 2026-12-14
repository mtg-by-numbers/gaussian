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
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[(M::DistinctTypesCountsCards, "cda-distinct-types-counts-cards")];

/// The toggle name a wrong lowering turns on (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::PrintedOffsetDropped => Some("cda-printed-offset-dropped"),
        M::ToughnessCountSetsPower => Some("cda-toughness-count-sets-power"),
        M::DistinctTypesCountsCards => None,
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
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PrintedOffsetDropped, "gx-front::lower::cda"),
    (M::ToughnessCountSetsPower, "gx-compile::cda"),
    (M::DistinctTypesCountsCards, "gx-view::chars::scope"),
];
