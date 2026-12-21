// group: GraveyardManaLegs + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::graveyard_mana_legs`: wrong engines of
//! mana abilities whose costs take graveyard cards or put cards there (CR
//! 118.3, 601.2g-h, 701.61a, 702.138a; `gx_core::control::activate::potential::legs::yard`,
//! #6480, #6529).

group! {
    GraveyardManaLegs;
    /// An escape cast holds back as many graveyard cards as its cost exiles,
    /// even when a mana ability's own sacrifice puts a card there first, so a
    /// payable escape cast is not listed (wrong, CR 601.2g-h, 702.138a).
    EscapeIgnoresManaSacrifice,
    /// A source whose graveyard leg has no card left still counts as a mana
    /// source, so another source's cost may not tap it and a payable cast is
    /// not listed (wrong, CR 118.3, 601.2h).
    YardSourceCountedWithoutCards,
    /// The potential counts no mana ability with a forage cost, so a cast its
    /// mana pays is not listed (wrong, CR 701.61a, 601.2g).
    ForageManaUncounted,
    /// An escape cast whose graveyard is short of the cards its cost exiles
    /// counts only the cards there now, not the ones a mana ability's own
    /// sacrifice puts there first, so a payable escape cast is not listed
    /// (wrong, CR 601.2g-h, 702.138a).
    EscapeCountIgnoresCardsToCome,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EscapeIgnoresManaSacrifice, "escape-ignores-mana-sacrifice"),
    (M::YardSourceCountedWithoutCards, "yard-source-counted-without-cards"),
    (M::ForageManaUncounted, "forage-mana-uncounted"),
    (
        M::EscapeCountIgnoresCardsToCome,
        "escape-count-ignores-cards-to-come",
    ),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EscapeIgnoresManaSacrifice,
        &["702.138a"],
        &["a-real-self-sacrificing-mana-creature-feeds-an-escape-exile"],
    ),
    (
        M::YardSourceCountedWithoutCards,
        &["118.3"],
        &["a-real-graveyard-mana-creature-with-no-card-left-is-tapped-for-another-cost"],
    ),
    (
        M::ForageManaUncounted,
        &["701.61a"],
        &["a-real-forage-source-and-a-graveyard-exile-spend-each-card-once"],
    ),
    (
        M::EscapeCountIgnoresCardsToCome,
        &["702.138a"],
        &["a-real-escape-short-of-cards-counts-the-card-a-mana-sacrifice-brings"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::EscapeIgnoresManaSacrifice,
        "gx-core::control::activate::potential::legs::yard",
    ),
    (
        M::YardSourceCountedWithoutCards,
        "gx-core::control::activate::potential::legs::yard",
    ),
    (
        M::ForageManaUncounted,
        "gx-core::control::activate::potential::legs::yard",
    ),
    (
        M::EscapeCountIgnoresCardsToCome,
        "gx-core::control::cast::origin::escape",
    ),
];
