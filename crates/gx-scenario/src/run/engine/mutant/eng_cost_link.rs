// group: EngCostLink + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_cost_link`: the engine point for cards
//! exiled to pay a cast cost (CR 607.2q), a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on` (docs/hld/16-scenarios.md, "Engine points").

group! {
    EngCostLink;
    /// A card exiled to pay a cost is given no link row, so nothing finds it.
    CostExileUnlinked,
    /// A paid card that left exile ends the carry: the cards after it are not found
    /// (wrong, CR 607.2q, 400.7).
    CarryEndsAtGoneCard,
}

/// The name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CostExileUnlinked, "cost-exile-unlinked"),
    (M::CarryEndsAtGoneCard, "cost-link-ends-at-a-gone-card"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CostExileUnlinked,
        &["607.2q"],
        &[
            "a-card-exiled-to-pay-is-found-by-each-card-exiled-with-it",
            "a-countered-spell-links-the-card-that-paid-to-nothing",
            "cards-delved-to-pay-are-all-found-by-the-permanent",
            "two-permanents-each-find-only-their-own-paid-cards",
        ],
    ),
    (
        M::CarryEndsAtGoneCard,
        &["607.2q"],
        &["a-delved-card-that-left-exile-does-not-hide-the-others"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CostExileUnlinked, "gx-core::control::cast::cost_link"),
    (M::CarryEndsAtGoneCard, "gx-core::control::cast::cost_link"),
];
