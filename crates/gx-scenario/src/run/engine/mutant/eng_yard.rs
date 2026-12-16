//! `gx-scenario::run::engine::mutant::eng_yard`: the engine points for a
//! static gated on a count of cards in its controller's graveyard, "as long as
//! there are seven or more cards in your graveyard" (CR 611.3a, 404.1;
//! M1P-18b). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngYard;
    /// A card moving into or out of a graveyard does not walk the static's
    /// source again, so its condition keeps the answer of the last walk
    /// (CR 611.3a).
    CountNotRewalked,
    /// Every seat's graveyard counts, not only the controller's own: the
    /// static's text is "your graveyard" (CR 611.3a).
    OtherSeatsCount,
    /// Every card in the graveyard counts, whatever its card types: the
    /// static's text names the cards it counts (CR 611.3a).
    TypeMaskIgnored,
    /// Every card in the graveyard counts, whatever its subtype: the static's
    /// text names the subtype it counts (CR 611.3a, 205.3).
    SubtypeIgnored,
    /// Every seat's graveyard counts for a subtype gate, not only the
    /// controller's own (CR 611.3a, 404.1).
    SubtypeOtherSeats,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CountNotRewalked, "static-yard-count-not-rewalked"),
    (M::OtherSeatsCount, "static-yard-count-any-owner"),
    (M::TypeMaskIgnored, "static-yard-count-any-type"),
    (M::SubtypeIgnored, "static-yard-subtype-ignored"),
    (M::SubtypeOtherSeats, "static-yard-subtype-any-owner"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CountNotRewalked,
        &["611.3a"],
        &[
            "threshold-turns-on-at-seven-cards",
            "a-graveyard-count-counts-only-its-card-types",
        ],
    ),
    (
        M::OtherSeatsCount,
        &["611.3a"],
        &["threshold-turns-on-at-seven-cards"],
    ),
    (
        M::TypeMaskIgnored,
        &["611.3a"],
        &["a-graveyard-count-counts-only-its-card-types"],
    ),
    (
        M::SubtypeIgnored,
        &["611.3a"],
        &["a-subtype-gate-counts-only-cards-of-its-subtype"],
    ),
    (
        M::SubtypeOtherSeats,
        &["611.3a"],
        &["a-subtype-gate-counts-only-cards-of-its-subtype"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CountNotRewalked, "gx-view::ce"),
    (M::OtherSeatsCount, "gx-view::chars::scope"),
    (M::TypeMaskIgnored, "gx-view::chars::scope"),
    (M::SubtypeIgnored, "gx-view::chars::scope"),
    (M::SubtypeOtherSeats, "gx-view::chars::scope"),
];
