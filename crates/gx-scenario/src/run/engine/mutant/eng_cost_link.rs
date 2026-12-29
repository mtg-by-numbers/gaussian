// group: EngCostLink + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_cost_link`: the engine point for cards
//! exiled to pay a cast cost (CR 607.2q), a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on` (docs/hld/16-scenarios.md, "Engine points").

group! {
    EngCostLink;
    /// A card exiled to pay a cost is given no link row, so nothing finds it.
    CostExileUnlinked,
}

/// The name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CostExileUnlinked, "cost-exile-unlinked"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CostExileUnlinked,
        &["607.2q"],
        &[
            "a-card-exiled-to-pay-is-found-by-each-card-exiled-with-it",
            "a-delved-card-that-left-exile-does-not-hide-the-others",
            "a-countered-spell-links-the-card-that-paid-to-nothing",
            "cards-delved-to-pay-are-all-found-by-the-permanent",
            "two-permanents-each-find-only-their-own-paid-cards",
            "a-real-knight-exiles-the-permanent-it-beheld-until-it-leaves",
            "a-real-sorcerer-is-paid-with-one-elemental-and-exiles-the-other",
            "a-real-warrior-gives-back-the-card-of-the-hand-it-beheld",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CostExileUnlinked, "gx-core::control::cast::cost_link"),
];
