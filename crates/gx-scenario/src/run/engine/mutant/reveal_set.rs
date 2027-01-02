// group: RevealSet + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::reveal_set`: the wrong compiles of cards revealed, looked
//! at or exiled as one set that later instructions read (CR 701.20a, 701.20e, 608.2c, 401.4,
//! 406.1); debug builds only.

#![allow(clippy::enum_variant_names)]

group! {
    RevealSet;
    /// A reveal until several cards match ends at the first (wrong, CR 701.20a).
    ShownUntilStopsAtTheFirst,
    /// The cards of the controller's library are revealed, not the player's (wrong, CR 701.20a).
    ShownUntilYourLibrary,
    /// The revealed cards that did not match stay on top (wrong, CR 401.4).
    ShownRestStaysOnTop,
    /// Only the cards revealed or moved that have not moved since are counted (wrong, CR 608.2i).
    ShownCountReadLate,
    /// Whether a revealed card is in the library is read before it is put elsewhere (wrong, CR 608.2c).
    ShownInLibraryReadEarly,
    /// Of each player, only the opponents reveal their top card (wrong, CR 101.4).
    ShownTopsOfOpponentsOnly,
    /// Every revealed card passes the test a later instruction makes (wrong, CR 608.2c).
    ShownTestIgnored,
    /// The random card is one of the controller's hand (wrong, CR 701.20a).
    ShownAtRandomFromYourHand,
    /// Every card of a revealed hand is counted (wrong, CR 608.2c).
    ShownHandFilterIgnored,
    /// Cards looked at and put back in any order stay in the order they were in (wrong, CR 401.4).
    LookedAtCardsStay,
    /// The exiled card that could be cast and was not stays in exile (wrong, CR 608.2c, 401.4).
    ExiledUntilUncastStays,
    /// Of a creature card and a land card put onto the battlefield together only the land card goes (wrong, CR 608.2c).
    TwoKindsMoveOne,
    /// The rest of the cards looked at, put away before those chosen, stays on top (wrong, CR 608.2c, 401.4).
    RestOfALookStays,
    /// The controller's library loses its top card too (wrong, CR 406.1).
    ExiledTopsOfEveryPlayer,
    /// "One of those cards" is one of each player's (wrong, CR 611.2a).
    OneOfTheExiledTopsIsOneOfEach,
    /// Hand cards revealed by a multi-card or chosen reveal are dropped from the kept set (wrong, CR 701.20a).
    ShownHandRevealDropped,
    /// Of the cards in the libraries, every one revealed is taken for one that passes the test (wrong, CR 608.2c).
    ShownLibraryTestLost,
}

/// The compile toggle each wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ShownUntilStopsAtTheFirst => "shown-until-stops-at-the-first",
        M::ShownUntilYourLibrary => "shown-until-your-library",
        M::ShownRestStaysOnTop => "shown-rest-stays-on-top",
        M::ShownCountReadLate => "shown-count-read-late",
        M::ShownInLibraryReadEarly => "shown-in-library-read-early",
        M::ShownTopsOfOpponentsOnly => "shown-tops-of-opponents-only",
        M::ShownTestIgnored => "shown-test-ignored",
        M::ShownAtRandomFromYourHand => "shown-at-random-from-your-hand",
        M::ShownHandFilterIgnored => "shown-hand-filter-ignored",
        M::LookedAtCardsStay => "looked-at-cards-stay",
        M::ExiledUntilUncastStays => "exiled-until-uncast-stays",
        M::TwoKindsMoveOne => "two-kinds-move-one",
        M::RestOfALookStays => "rest-of-a-look-stays",
        M::ExiledTopsOfEveryPlayer => "exiled-tops-of-every-player",
        M::OneOfTheExiledTopsIsOneOfEach => "one-of-the-exiled-tops-is-one-of-each",
        M::ShownHandRevealDropped => "shown-hand-reveal-dropped",
        M::ShownLibraryTestLost => "shown-library-test-lost",
    }
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong compile, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ShownUntilStopsAtTheFirst, &["701.20b"], &["a-real-reveal-until-two-lands-puts-both-down", "a-real-reveal-until-two-lands-has-both-sacrificed-at-the-end-step"]),
    (
        M::ShownUntilYourLibrary,
        &["701.20b"],
        &[
            "a-real-reveal-until-four-lands-empties-an-opponents-library",
            "a-real-pirate-reveals-until-an-opponents-historic-permanent-and-loses-life-equal-to-its-mana-value",
        ],
    ),
    (M::ShownRestStaysOnTop, &["701.20b"], &["a-real-reveal-until-two-lands-leaves-the-rest-under-the-library"]),
    (M::ShownCountReadLate, &["701.20b", "608.2i"], &["a-real-reveal-until-an-artifact-counts-every-card-revealed", "a-real-discarded-hand-counts-the-card-that-came-back"]),
    (M::ShownInLibraryReadEarly, &["701.20b"], &["a-real-reveal-at-end-step-asks-nothing-more-once-the-card-is-on-the-battlefield"]),
    (M::ShownTopsOfOpponentsOnly, &["701.20b"], &["a-real-top-card-of-each-library-makes-a-token-for-each-nonland"]),
    (M::ShownTestIgnored, &["701.20b"], &["a-real-attack-pumps-attackers-for-each-nonland-top-card", "a-real-reveal-with-one-land-in-the-library-puts-that-one"]),
    (M::ShownAtRandomFromYourHand, &["701.20a"], &["a-real-random-card-of-a-hand-deals-its-mana-value"]),
    (M::ShownHandFilterIgnored, &["701.20a"], &["a-real-revealed-hand-draws-for-its-lands-of-a-type-and-cards-of-a-colour", "a-real-hand-is-still-revealed-when-the-chosen-creature-left"]),
    (M::LookedAtCardsStay, &["701.20e"], &["a-real-look-orders-another-players-top-cards-then-may-shuffle"]),
    (M::ExiledUntilUncastStays, &["401.4"], &["a-real-exile-until-an-instant-casts-it-or-puts-all-under-the-library"]),
    (M::TwoKindsMoveOne, &["608.2h"], &["a-real-hit-puts-the-last-two-cards-of-a-library-down-together"]),
    (M::RestOfALookStays, &["608.2h"], &["a-real-look-puts-a-land-down-and-a-creature-card-in-hand", "a-real-look-that-takes-nothing-puts-all-five-under-the-library"]),
    (M::ExiledTopsOfEveryPlayer, &["406.1"], &["a-real-exile-of-each-opponents-top-card-lets-its-controller-cast-them"]),
    (M::OneOfTheExiledTopsIsOneOfEach, &["118.3"], &["a-real-rat-lets-one-of-four-exiled-cards-be-played-for-life"]),
    (
        M::ShownHandRevealDropped,
        &["701.20a", "701.20b"],
        &[
            "a-real-wizard-reveals-x-random-cards-and-discards-every-matching-card-revealed",
            "a-real-sorcery-reveals-a-hand-card-and-puts-it-down-when-it-shares-a-permanents-name",
            "a-real-elf-reveals-a-creature-from-hand-and-puts-it-onto-the-battlefield",
        ],
    ),
    (
        M::ShownLibraryTestLost,
        &["701.20b"],
        &[
            "a-real-top-card-of-each-library-is-copied-as-a-small-flier-for-each-creature",
            "a-real-copying-of-revealed-creatures-is-doubled-and-leaves-out-who-left",
            "a-real-reveal-without-a-creature-card-returns-the-spell-but-not-its-copy",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ShownUntilStopsAtTheFirst, "gx-compile::routine::reveal_set"),
    (M::ShownUntilYourLibrary, "gx-compile::routine::reveal_set"),
    (M::ShownRestStaysOnTop, "gx-front::lower::lanes::shown_set"),
    (M::ShownCountReadLate, "gx-compile::routine::look_back"),
    (M::ShownInLibraryReadEarly, "gx-compile::routine::look_back"),
    (M::ShownTopsOfOpponentsOnly, "gx-compile::routine::reveal_set"),
    (M::ShownTestIgnored, "gx-front::lower::lanes::shown_set"),
    (M::ShownAtRandomFromYourHand, "gx-compile::routine::reveal_set"),
    (M::ShownHandFilterIgnored, "gx-front::lower::lanes::shown_set"),
    (M::LookedAtCardsStay, "gx-front::lower::library::look_read"),
    (M::ExiledUntilUncastStays, "gx-front::lower::library::until"),
    (M::TwoKindsMoveOne, "gx-compile::routine::pick"),
    (M::RestOfALookStays, "gx-compile::routine::each_obj"),
    (M::ExiledTopsOfEveryPlayer, "gx-front::lower::lanes::exiled_tops"),
    (M::OneOfTheExiledTopsIsOneOfEach, "gx-front::lower::player_rule::top"),
    (M::ShownHandRevealDropped, "gx-compile::routine::reveal_set"),
    (M::ShownLibraryTestLost, "gx-front::lower::lanes::shown_set"),
];
