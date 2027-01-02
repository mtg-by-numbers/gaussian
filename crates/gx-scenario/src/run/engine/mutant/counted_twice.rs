// group: CountedTwice + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::counted_twice`: the wrong engines of a play the count pays
//! for with one thing used for two costs (CR 118.3, 119.4, 601.2h, 602.2b). A variant is a
//! one-line wrong branch behind `gx_state::mutant::on("name")` in `gx-core::control::question::twice`
//! or `gx-core::control::cast::twice` (docs/hld/16-scenarios.md, "Engine points"). Debug builds only.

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
    /// The judge is asked at the price without what a target takes off (wrong, CR 601.2f).
    AskedAtTheFullPrice,
    /// The judge's no at the least X answers for a higher one that costs less (wrong, CR 202.3e, 601.2f).
    AskedAtTheLeastX,
    /// What is given up for the mana of an ability still pays that ability's own cost (wrong, CR 118.3, 601.2g).
    GivenUpSourceStillTaps,
    /// What the count did not find to its end cannot be paid (wrong, CR 601.2g, 605.3a).
    EarlyEndIsANo,
    /// A cast is given up as it begins where the judge does not know (wrong, CR 601.2g).
    DoubtGivesTheCastUp,
    /// Two parts of a cost that take graveyard cards want the same kind of card (wrong, CR 118.3, 601.2h).
    GraveyardPartsShareAKind,
    /// A cast from elsewhere than a hand is asked about only for the cost that something names (wrong, CR 601.2a, 601.2g).
    FromElsewhereUnasked,
    /// A cost of a counter is asked about apart from the mana (wrong, CR 601.2g, 601.2h).
    CounterCostAskedApart,
    /// Counters taken from among permanents are not asked about beside the mana (wrong, CR 118.3, 602.2b).
    CounterPartNotAsked,
    /// The counters of a cost are added up once, whatever the mana takes of them (wrong, CR 118.3, 601.2h).
    CountersSumReadOnce,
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
    (M::AskedAtTheFullPrice, "listing-asks-at-the-full-price-only"),
    (M::AskedAtTheLeastX, "listing-asks-at-the-least-x"),
    (
        M::GivenUpSourceStillTaps,
        "listing-given-up-source-still-taps",
    ),
    (M::EarlyEndIsANo, "listing-early-end-is-a-no"),
    (M::DoubtGivesTheCastUp, "announced-search-unasked"),
    (M::GraveyardPartsShareAKind, "graveyard-parts-share-a-kind"),
    (M::FromElsewhereUnasked, "cast-from-elsewhere-unasked"),
    (M::CounterCostAskedApart, "counter-cost-asked-apart"),
    (M::CounterPartNotAsked, "counter-part-not-asked"),
    (M::CountersSumReadOnce, "counters-sum-read-once"),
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
            "a-hand-card-is-the-discard-or-the-mana-of-a-cast-from-a-graveyard",
            "a-hand-card-is-the-discard-or-the-mana-of-a-spell-given-flashback",
            "a-card-exiled-for-mana-is-not-exiled-for-the-cost-of-a-cast-from-a-graveyard",
            "a-card-exiled-for-mana-is-not-one-of-the-three-of-a-forage-too",
            "the-one-creature-card-is-the-cost-or-the-mana-of-a-cast-from-the-library",
            "the-last-life-is-the-cost-or-the-mana-of-a-cast-from-a-graveyard",
            "the-last-life-is-the-one-cost-or-the-mana-of-a-cast-from-a-graveyard",
            "a-real-cleric-has-no-spell-for-three-creatures-that-make-its-mana",
            "a-real-exiled-card-that-asks-for-a-creature-is-not-paid-with-the-one-given-up-for-mana",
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
        M::GivenUpSourceStillTaps,
        &["118.3"],
        &["a-real-creature-given-up-for-its-own-fee-does-not-tap-for-three"],
    ),
    (
        M::EarlyEndIsANo,
        &["601.2g"],
        &["a-real-spell-is-listed-for-six-mana-through-two-artifacts-that-cost-one"],
    ),
    (
        M::DoubtGivesTheCastUp,
        &["601.2g"],
        &["a-real-spell-begun-while-no-life-can-be-paid-goes-on-the-stack", "a-real-kicker-beside-x-is-offered-where-a-lands-counters-pay-it"],
    ),
    (M::GraveyardPartsShareAKind, &["118.3"], &["a-noncreature-given-up-for-mana-is-one-of-any-three-cards-beside-three-creatures"]),
    (M::FromElsewhereUnasked, &["601.2g"], &["a-real-spell-on-the-library-is-paid-with-what-a-mana-ability-puts-in-the-graveyard", "a-real-sorcery-in-a-graveyard-is-cast-with-mana-for-sorceries-alone"]),
    (M::CounterCostAskedApart, &["601.2g"], &["a-real-creature-given-up-for-mana-takes-a-minus-counter-from-another-one"]),
    (M::CounterPartNotAsked, &["118.3"], &["counters-from-among-creatures-do-not-pay-for-their-own-cost", "four-counters-do-not-pay-three-mana-and-three-counters"]),
    (M::CountersSumReadOnce, &["118.3"], &["two-charge-counters-and-the-one-that-makes-the-mana-are-not-three"]),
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
    (M::AskedAtTheFullPrice, "gx-core::control::cast::twice"),
    (M::AskedAtTheLeastX, "gx-core::control::cast::costmods::eased"),
    (M::GivenUpSourceStillTaps, "gx-core::control::cast::twice"),
    (M::EarlyEndIsANo, "gx-core::control::cast::list_help"),
    (M::DoubtGivesTheCastUp, "gx-core::control::cast::kick"),
    (M::GraveyardPartsShareAKind, "gx-core::control::question::packed"),
    (M::FromElsewhereUnasked, "gx-core::control::cast::question"),
    (M::CounterCostAskedApart, "gx-core::control::question"),
    (M::CounterPartNotAsked, "gx-core::control::activate::afford"),
    (M::CountersSumReadOnce, "gx-core::control::question::packed"),
];
