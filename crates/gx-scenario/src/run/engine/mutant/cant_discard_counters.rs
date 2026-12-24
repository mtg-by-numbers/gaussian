// group: CantDiscardCounters + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::cant_discard_counters`: wrong engines for
//! a discard or a cost of counters that an effect says can't happen (CR 101.3,
//! 608.2d, 614.17b). Each engine point is a cold `gx_state::mutant::on` point in
//! `gx-core`. Debug builds only.

group! {
    CantDiscardCounters;
    /// "Discard a card" lists a card that can't be discarded, and picking it
    /// does nothing (wrong, CR 608.2d).
    DiscardOffersAForbiddenCard,
    /// "Discard your hand" is paid by the cards that can go (wrong, CR 614.17b).
    DiscardHandPaysWithTheRest,
    /// A cost that puts or removes counters is payable though it can't happen
    /// (wrong, CR 614.17b).
    CantCounterCostPayable,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::DiscardOffersAForbiddenCard,
        "discard-offers-a-forbidden-card",
    ),
    (
        M::DiscardHandPaysWithTheRest,
        "discard-hand-pays-with-the-rest",
    ),
    (M::CantCounterCostPayable, "cant-counter-cost-payable"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DiscardOffersAForbiddenCard,
        &["614.17b"],
        &[
            "a-discard-leaves-out-the-cards-that-cant-be-discarded",
            "the-cleanup-discard-leaves-out-the-cards-that-cant-be-discarded",
            "when-each-player-discards-each-picks-only-a-card-that-can-be-discarded",
        ],
    ),
    (
        M::DiscardHandPaysWithTheRest,
        &["614.17b"],
        &["a-cost-that-discards-the-hand-needs-every-card-to-go"],
    ),
    (
        M::CantCounterCostPayable,
        &["614.17b"],
        &[
            "a-cost-that-puts-counters-is-not-offered-when-none-can-be-put",
            "a-cost-that-removes-counters-is-not-offered-when-none-can-be-removed",
            "a-real-cost-that-puts-counters-on-a-chosen-creature-is-not-offered-when-none-can-be-put",
            "a-real-cost-that-takes-counters-from-a-chosen-permanent-is-not-offered-when-none-can-be-removed",
        ],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::DiscardOffersAForbiddenCard,
        "gx-core::control::choose",
    ),
    (
        M::DiscardHandPaysWithTheRest,
        "gx-core::control::activate::costs",
    ),
    (
        M::CantCounterCostPayable,
        "gx-core::control::activate::costs",
    ),
];
