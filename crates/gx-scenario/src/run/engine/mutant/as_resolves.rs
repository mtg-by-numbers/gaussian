// group: AsResolves + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::as_resolves`: wrong engines for a spell an effect sends elsewhere than to a
//! graveyard as it resolves (CR 608.2n, 614.1a), behind `toggle::on("name")` ([`toggle`]) or `gx_state::mutant::on`
//! ([`POINTS`]); debug builds only.

group! {
    AsResolves;
    /// A spell that is countered is exiled too (CR 608.2n, 614.6).
    CounteredExiledToo,
    /// The exiled card is not linked to what exiled it (CR 607.2a).
    ExiledSpellUnlinked,
    /// A spell of another owner is exiled as well (CR 608.2n).
    AnyOwnersSpellExiled,
    /// "From your hand" is left out beside an "if" (CR 603.4).
    HandBesideIfDropped,
    /// Rebound that an effect gives has no trigger at the next upkeep (CR 702.88a).
    GivenReboundNoUpkeep,
    /// An effect about a spell that is gone holds its row until the turn ends, and the table runs full (CR 614.1a).
    RowOfAGoneSpellStays,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::RowOfAGoneSpellStays, "resolved-spell-row-stays"),
];

/// The toggle name a wrong lowering or compile turns on (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::CounteredExiledToo => Some("as-resolves-however-it-leaves"),
        M::ExiledSpellUnlinked => Some("resolved-spell-unlinked"),
        M::AnyOwnersSpellExiled => Some("resolved-spell-of-any-owner"),
        M::HandBesideIfDropped => Some("cast-zone-lost-beside-an-if"),
        M::GivenReboundNoUpkeep => Some("given-rebound-has-no-upkeep"),
        M::RowOfAGoneSpellStays => None,
    }
}

/// No engine point is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// The CR ids and the scenarios each must fail on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::CounteredExiledToo, &["608.2n"], &["a-real-spell-that-is-countered-is-not-plotted"]),
    (M::ExiledSpellUnlinked, &["607.2a"], &["a-real-artifact-casts-one-of-four-spells-it-exiled-as-they-resolved"]),
    (M::AnyOwnersSpellExiled, &["608.2n"], &["a-real-angel-leaves-another-players-spell-to-its-owners-graveyard"]),
    (M::HandBesideIfDropped, &["702.88a"], &["a-real-creature-that-attacked-gives-no-rebound-to-a-spell-from-the-graveyard"]),
    (M::GivenReboundNoUpkeep, &["702.88a"], &["a-real-creature-that-attacked-gives-a-spell-rebound", "a-real-walker-gives-the-next-spell-rebound-and-no-other", "a-real-god-gives-rebound-to-its-players-instants-from-their-hand-alone"]),
    (M::RowOfAGoneSpellStays, &["614.1a"], &["more-real-spells-are-exiled-as-they-resolve-in-one-turn-than-the-table-has-rows"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CounteredExiledToo, "gx-compile::routine::m1p_zonerepl"),
    (M::ExiledSpellUnlinked, "gx-compile::routine::cast_permit"),
    (M::AnyOwnersSpellExiled, "gx-front::lower::effect_on::resolves"),
    (M::HandBesideIfDropped, "gx-front::lower::ability"),
    (M::GivenReboundNoUpkeep, "gx-compile::layout"),
    (M::RowOfAGoneSpellStays, "gx-core::exec::shield"),
];
