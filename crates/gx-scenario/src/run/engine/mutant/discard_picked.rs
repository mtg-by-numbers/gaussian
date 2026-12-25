// group: DiscardPicked + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::discard_picked`: the wrong compiles of a discard of
//! picked cards, of every card that matches, of all but some, and of a card chosen among
//! those a player shows (CR 608.2d, 701.9a, 701.20a); debug builds only.

#![allow(clippy::enum_variant_names)]

group! {
    DiscardPicked;
    /// A pick among the cards of one kind offers every card (wrong, CR 608.2d).
    DiscardPickDropsFilter,
    /// A pick of up to a number must take that number (wrong, CR 608.2d).
    DiscardPickForced,
    /// A discard of every card that matches takes the whole hand (wrong, CR 701.9a).
    DiscardMatchingTakesAll,
    /// The cards a player chose to keep are discarded too (wrong, CR 608.2d).
    DiscardAllButKeepsNone,
    /// Every card of the hand is shown, not the number asked for (wrong, CR 701.20a).
    DiscardShownIsTheHand,
    /// The other player picks which cards of the hand are shown (wrong, CR 608.2d).
    DiscardShownPickedByTheChooser,
    /// The player who shows the cards chooses which is discarded (wrong, CR 608.2d).
    DiscardShownOwnerChooses,
    /// A card shown that does not match can be chosen (wrong, CR 608.2d).
    DiscardShownDropsFilter,
    /// A choice that may take no card must take one (wrong, CR 608.2d).
    DiscardShownForced,
}

/// The compile toggle each wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::DiscardPickDropsFilter => "discard-pick-drops-filter",
        M::DiscardPickForced => "discard-pick-forced",
        M::DiscardMatchingTakesAll => "discard-matching-takes-all",
        M::DiscardAllButKeepsNone => "discard-all-but-keeps-none",
        M::DiscardShownIsTheHand => "discard-shown-is-the-hand",
        M::DiscardShownPickedByTheChooser => "discard-shown-picked-by-the-chooser",
        M::DiscardShownOwnerChooses => "discard-shown-owner-chooses",
        M::DiscardShownDropsFilter => "discard-shown-drops-filter",
        M::DiscardShownForced => "discard-shown-forced",
    }
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong compile, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DiscardPickDropsFilter,
        &["701.9a"],
        &["a-real-discard-of-any-number-of-creature-cards-grows-its-source"],
    ),
    (
        M::DiscardPickForced,
        &["701.9a"],
        &["a-real-discard-of-up-to-two-cards-draws-that-many"],
    ),
    (
        M::DiscardMatchingTakesAll,
        &["701.9a"],
        &["a-real-revealed-hand-loses-every-nonland-card"],
    ),
    (
        M::DiscardAllButKeepsNone,
        &["701.9a"],
        &["a-real-player-keeps-one-card-and-discards-the-rest"],
    ),
    (
        M::DiscardShownIsTheHand,
        &["701.20a"],
        &["a-real-hand-shows-three-cards-its-owner-picks-and-loses-one"],
    ),
    (
        M::DiscardShownPickedByTheChooser,
        &["701.20a"],
        &["a-real-hand-shows-three-cards-its-owner-picks-and-loses-one"],
    ),
    (
        M::DiscardShownOwnerChooses,
        &["701.20a"],
        &["a-real-hand-shows-three-cards-its-owner-picks-and-loses-one"],
    ),
    (
        M::DiscardShownDropsFilter,
        &["701.20a"],
        &["a-real-revealed-hand-may-lose-a-card-that-matches"],
    ),
    (
        M::DiscardShownForced,
        &["701.20a"],
        &["a-real-revealed-hand-may-lose-a-card-that-matches"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::DiscardPickDropsFilter,
        "gx-compile::routine::discard::picked",
    ),
    (M::DiscardPickForced, "gx-compile::routine::discard::picked"),
    (
        M::DiscardMatchingTakesAll,
        "gx-compile::routine::discard::picked",
    ),
    (
        M::DiscardAllButKeepsNone,
        "gx-compile::routine::discard::picked",
    ),
    (
        M::DiscardShownIsTheHand,
        "gx-compile::routine::discard::shown",
    ),
    (
        M::DiscardShownPickedByTheChooser,
        "gx-compile::routine::discard::shown",
    ),
    (
        M::DiscardShownOwnerChooses,
        "gx-compile::routine::discard::shown",
    ),
    (
        M::DiscardShownDropsFilter,
        "gx-compile::routine::discard::shown",
    ),
    (M::DiscardShownForced, "gx-compile::routine::discard::shown"),
];
