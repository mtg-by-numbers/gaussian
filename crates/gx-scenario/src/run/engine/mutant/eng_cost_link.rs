// group: EngCostLink + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_cost_link`: the engine point for cards
//! exiled to pay a cast cost (CR 607.2q), a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on` (docs/hld/16-scenarios.md, "Engine points").

group! {
    EngCostLink;
    /// A card exiled to pay a cost is given no link row, so nothing finds it.
    CostExileUnlinked,
    /// A copy of the spell refers to none of the cards that paid for the original (CR 707.10).
    CopyForgetsTheCardItsCostExiled,
    /// Nothing convoked a copy of the spell (CR 707.10).
    CopyForgetsWhatConvokedItsOriginal,
    /// What paid for a spell is forgotten as the spell leaves the stack, before it is copied (CR 608.2h).
    PaidCardsOfAGoneSpellAreFreed,
}

/// The name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CostExileUnlinked, "cost-exile-unlinked"),
    (M::CopyForgetsTheCardItsCostExiled, "copy-forgets-the-card-its-cost-exiled"),
    (M::CopyForgetsWhatConvokedItsOriginal, "copy-forgets-what-convoked-its-original"),
    (M::PaidCardsOfAGoneSpellAreFreed, "paid-cards-of-a-gone-spell-are-freed"),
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
    (
        M::CopyForgetsTheCardItsCostExiled,
        &["707.10"],
        &[
            "a-real-token-of-a-copied-spell-gives-back-the-card-its-original-exiled-as-a-cost",
            "a-real-token-gives-back-the-card-that-paid-for-an-original-that-was-countered",
            "a-real-token-of-a-copied-spell-returns-a-card-that-was-delved-for-its-original",
            "a-real-token-of-a-copied-spell-returns-the-card-that-was-beheld-for-its-original",
        ],
    ),
    (
        M::CopyForgetsWhatConvokedItsOriginal,
        &["707.10"],
        &["a-real-token-of-a-copied-spell-puts-counters-on-what-convoked-the-original"],
    ),
    (
        M::PaidCardsOfAGoneSpellAreFreed,
        &["707.10"],
        &["a-real-copy-of-a-countered-spell-returns-the-card-that-paid-for-it"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CostExileUnlinked, "gx-core::control::cast::cost_link"),
    (M::CopyForgetsTheCardItsCostExiled, "gx-core::control::cast::cost_link"),
    (M::CopyForgetsWhatConvokedItsOriginal, "gx-core::control::cast::cost_link"),
    (M::PaidCardsOfAGoneSpellAreFreed, "gx-core::control::links"),
];
