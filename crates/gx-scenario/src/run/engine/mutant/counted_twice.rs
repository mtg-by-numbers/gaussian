// group: CountedTwice + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::counted_twice`: the wrong engines of a play the count pays
//! for with one thing used for two costs (CR 118.3, 119.4, 601.2h, 602.2b). A variant is a
//! one-line wrong branch behind `gx_state::mutant::on("name")` in `gx-core::control::question::twice`
//! `gx-core::control::question::offered` or `gx-core::control::cast::twice` (docs/hld/16-scenarios.md, "Engine points"). Debug builds only.

group! {
    CountedTwice;
    /// One thing pays two costs in the listing (wrong, CR 118.3).
    OneThingPaysTwoCosts,
    /// What the judge does not know hides the play (wrong, CR 601.2h).
    DoubtHidesAPlay,
    /// The life a Phyrexian symbol takes is there for a mana ability too (wrong, CR 119.4).
    SymbolLifeIsThereForMana,
    /// The judge is asked where the card's own move changes what a mana ability may take (wrong, CR 601.2a).
    AskedBeforeTheCardMoves,
    /// The judge is asked where any mana pays for the spell (wrong, CR 609.4b).
    AskedBesideManaOfAnyType,
    /// The judge is asked at the price without what a target takes off (wrong, CR 601.2f).
    AskedAtTheFullPrice,
    /// The judge's no at the least X answers for a higher one that costs less (wrong, CR 202.3e, 601.2f).
    AskedAtTheLeastX,
    /// The packed search is not asked: the count and the judge alone make the list (wrong, CR 602.2b).
    SearchUnasked,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OneThingPaysTwoCosts, "listing-counts-one-thing-twice"),
    (M::DoubtHidesAPlay, "listing-doubt-hides-a-play"),
    (
        M::SymbolLifeIsThereForMana,
        "listing-symbol-life-is-there-for-mana",
    ),
    (
        M::AskedBeforeTheCardMoves,
        "listing-asks-before-the-card-moves",
    ),
    (
        M::AskedBesideManaOfAnyType,
        "listing-asks-beside-mana-of-any-type",
    ),
    (M::AskedAtTheFullPrice, "listing-asks-at-the-full-price-only"),
    (M::AskedAtTheLeastX, "listing-asks-at-the-least-x"),
    (M::SearchUnasked, "listing-search-unasked"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// The rules and scenarios each variant is built to break.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OneThingPaysTwoCosts,
        &["118.3"],
        &[
            "a-real-graveyard-card-pays-an-ability-or-its-mana-not-both",
            "a-real-graveyard-card-pays-an-ability-or-its-mana-not-both-mana-source-first",
            "a-real-life-cost-and-a-life-mana-ability-need-the-sum",
            "a-real-creature-convokes-or-makes-restricted-mana-not-both",
            "a-creature-tapped-for-another-s-mana-does-not-convoke",
            "a-graveyard-card-a-paid-mana-ability-exiles-does-not-pay-the-cost-it-makes-mana-for",
        ],
    ),
    (
        M::DoubtHidesAPlay,
        &["118.3"],
        &["a-life-cost-is-paid-beside-a-mana-ability-that-costs-energy"],
    ),
    (
        M::SymbolLifeIsThereForMana,
        &["107.4f"],
        &[
            "a-phyrexian-symbol-and-a-life-mana-ability-need-the-sum",
            "a-phyrexian-symbol-of-an-ability-and-its-life-need-the-sum",
        ],
    ),
    (
        M::AskedBeforeTheCardMoves,
        &["601.2g"],
        &["a-convoke-spell-is-listed-for-a-creature-its-own-move-makes-small-enough-to-tap"],
    ),
    (
        M::AskedBesideManaOfAnyType,
        &["609.4b"],
        &["mana-a-tapped-creature-gives-pays-as-any-type-for-a-convoke-spell"],
    ),
    (
        M::AskedAtTheFullPrice,
        &["118.3"],
        &["a-real-spell-at-the-price-of-its-target-is-paid-with-the-sum-of-its-life-and-its-mana-s"],
    ),
    (
        M::AskedAtTheLeastX,
        &["118.3"],
        &["a-real-spell-only-a-higher-x-makes-payable-is-paid-by-creatures-tapped-for-mana"],
    ),
    (
        M::SearchUnasked,
        &["602.2b"],
        &[
            "a-real-sacrifice-cost-beside-two-sources-given-up-for-mana-is-not-offered",
            "a-real-craft-is-offered-when-its-mana-takes-one-artifact-twice",
            "a-real-craft-is-offered-beside-mana-that-exiles-cards-from-the-graveyard",
            "a-real-craft-is-offered-beside-mana-that-gives-up-a-creature",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OneThingPaysTwoCosts, "gx-core::control::question::twice"),
    (M::DoubtHidesAPlay, "gx-core::control::question::twice"),
    (
        M::SymbolLifeIsThereForMana,
        "gx-core::control::question::twice",
    ),
    (M::AskedBeforeTheCardMoves, "gx-core::control::cast::twice"),
    (M::AskedBesideManaOfAnyType, "gx-core::control::cast::twice"),
    (M::AskedAtTheFullPrice, "gx-core::control::cast::twice"),
    (M::AskedAtTheLeastX, "gx-core::control::cast::costmods::eased"),
    (M::SearchUnasked, "gx-core::control::question::offered"),
];
