// group: AsResolves + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::as_resolves`: wrong engines for a spell an effect sends elsewhere than to a
//! graveyard as it resolves (CR 608.2n, 614.1a), each behind `toggle::on("name")` ([`toggle`] names it); debug builds only.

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
}

/// The toggle name a wrong lowering or compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::CounteredExiledToo => "as-resolves-however-it-leaves",
        M::ExiledSpellUnlinked => "resolved-spell-unlinked",
        M::AnyOwnersSpellExiled => "resolved-spell-of-any-owner",
        M::HandBesideIfDropped => "cast-zone-lost-beside-an-if",
        M::GivenReboundNoUpkeep => "given-rebound-has-no-upkeep",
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
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CounteredExiledToo, "gx-compile::routine::m1p_zonerepl"),
    (M::ExiledSpellUnlinked, "gx-compile::routine::cast_permit"),
    (M::AnyOwnersSpellExiled, "gx-front::lower::effect_on::resolves"),
    (M::HandBesideIfDropped, "gx-front::lower::ability"),
    (M::GivenReboundNoUpkeep, "gx-compile::layout"),
];
