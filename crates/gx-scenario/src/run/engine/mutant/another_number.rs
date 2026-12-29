// group: AnotherNumber + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::another_number`: wrong engines for a player's deed of which there is another
//! number or none, and for what a card is put onto the battlefield attached to. Compiled in a debug build only.

group! {
    AnotherNumber;
    /// A mill of another number of cards is one card more (CR 614.1a).
    MilledOneMore,
    /// Rad counters pay off only for as many cards as there were counters (CR 122.1i).
    RadCountsItsOwn,
    /// A player who would begin an extra turn begins it, whatever has them skip it (CR 500.11, 614.10).
    NoTurnIsExtra,
    /// A card put onto the battlefield attached to one chosen may be put on one it can't be attached to (CR 303.4i, 608.2d).
    PutOffersAnyHost,
    /// No Aura enters attached to a player (CR 303.4h, 702.5d).
    PutOnNoPlayer,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::MilledOneMore, "milled-one-more"),
    (M::RadCountsItsOwn, "rad-counts-its-own-number"),
    (M::NoTurnIsExtra, "extra-turn-is-any-turn"),
    (M::PutOffersAnyHost, "put-attached-offers-any-host"),
    (M::PutOnNoPlayer, "put-attached-to-no-player"),
];

/// No engine point is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// The CR ids and the scenarios each must fail on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::MilledOneMore, &["616.1"], &["the-milling-player-orders-twice-as-many-and-four-more-of-real-cards"]),
    (M::MilledOneMore, &["701.17a"], &["an-opponent-mills-four-cards-more-than-a-real-spell-says", "a-mill-of-more-cards-is-changed-before-a-real-line-exiles-each", "a-mill-of-more-cards-than-the-library-has-takes-them-all", "two-opponents-real-stones-each-add-four-cards-to-a-mill", "the-cards-an-effect-adds-to-a-mill-are-milled-this-way", "rad-counters-cost-life-for-each-nonland-card-of-a-doubled-mill", "rad-counters-of-a-doubled-mill-of-spells-are-all-removed-and-life-is-lost-for-each"]),
    (M::RadCountsItsOwn, &["122.1i"], &["rad-counters-of-a-doubled-mill-of-spells-are-all-removed-and-life-is-lost-for-each"]),
    (M::NoTurnIsExtra, &["614.6"], &["a-real-pendant-has-a-player-skip-an-extra-turn-that-would-begin", "an-opponent-of-a-real-troubles-controller-skips-an-extra-turn"]),
    (M::PutOffersAnyHost, &["303.4h"], &["a-real-seer-puts-an-aura-only-on-a-creature-of-its-player-that-it-can-enchant", "a-real-seers-aura-is-not-offered-a-creature-that-other-auras-may-not-enchant"]),
    (M::PutOffersAnyHost, &["303.4i"], &["a-real-seers-aura-stays-in-the-graveyard-when-no-creature-may-have-it"]),
    (M::PutOnNoPlayer, &["303.4h"], &["a-real-shaman-puts-a-curse-from-the-library-on-the-player-it-targeted"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MilledOneMore, "gx-core::replace::milled"),
    (M::RadCountsItsOwn, "gx-core::control::rad"),
    (M::NoTurnIsExtra, "gx-core::replace::qual"),
    (M::PutOffersAnyHost, "gx-core::exec::library::put_attached"),
    (M::PutOnNoPlayer, "gx-core::exec::library::put_attached"),
];
