// group: LookPlaces + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::look_places`: the wrong engines of a look
//! at the top cards of a library (CR 701.20e) that puts them into the graveyard,
//! into exile, into the hand or back on top, or that is of another player's library.
//! Each is a wrong compile behind `toggle::on("name")` ([`toggle`] names it);
//! debug builds only.

group! {
    LookPlaces;
    /// Your own library is looked at where another player's is named (wrong,
    /// CR 701.20e).
    LooksAtYourLibrary,
    /// The library's owner looks, chooses and orders (wrong,
    /// CR 701.20e, 608.2d).
    LibraryOwnerChooses,
    /// The card taken goes to the bottom of the library (wrong,
    /// CR 400.7j).
    LookTakeToTheBottom,
    /// The others go to the graveyard, whatever place is named (wrong,
    /// CR 608.2c).
    LookRestToTheGraveyard,
    /// "Put one of them on the bottom" may be passed over, and the card is exiled with the other
    /// (wrong, CR 608.2c).
    LookBottomMayBeSkipped,
    /// A look-take that exiles a card hides the exile result from a following instruction
    /// that grants permission to cast it (wrong, CR 608.2c, 701.20e).
    LookExileHidesResult,
}

/// The toggle name a wrong compile turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::LooksAtYourLibrary => "look-other-reads-yours",
        M::LibraryOwnerChooses => "look-other-owner-chooses",
        M::LookTakeToTheBottom => "look-take-to-the-bottom",
        M::LookRestToTheGraveyard => "look-rest-to-the-graveyard",
        M::LookBottomMayBeSkipped => "look-bottom-may-be-skipped",
        M::LookExileHidesResult => "look-exile-hides-result",
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::LooksAtYourLibrary, &["701.20e"], &["a-real-look-at-another-library-puts-one-back-and-buries-the-rest"]),
    (M::LibraryOwnerChooses, &["701.20e"], &["a-real-look-at-an-opponents-library-orders-the-cards-put-back"]),
    (M::LookTakeToTheBottom, &["401.4"], &["a-real-look-puts-a-card-back-on-top-and-buries-the-rest"]),
    (M::LookTakeToTheBottom, &["701.20e"], &["a-real-look-at-another-library-exiles-any-number-face-up"]),
    (M::LookRestToTheGraveyard, &["701.20b"], &["a-real-reveal-of-two-cards-puts-the-lands-down-and-the-rest-in-hand"]),
    (M::LookRestToTheGraveyard, &["701.20e"], &["a-real-look-puts-one-card-in-hand-and-exiles-the-rest"]),
    (M::LookRestToTheGraveyard, &["701.24a"], &["a-real-look-at-twenty-cards-puts-lands-down-then-shuffles"]),
    (M::LookBottomMayBeSkipped, &["101.3"], &["a-real-look-at-a-library-of-two-cards-exiles-none"]),
    (
        M::LookExileHidesResult,
        &["611.1"],
        &[
            "a-real-look-exiles-a-creature-to-cast-and-triggers-next-combat",
            "a-real-attack-look-exiles-a-legendary-creature-to-cast-for-free",
        ],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LooksAtYourLibrary, "gx-compile::routine::m1p_look"),
    (M::LibraryOwnerChooses, "gx-compile::routine::m1p_look"),
    (M::LookTakeToTheBottom, "gx-compile::routine::m1p_look"),
    (M::LookRestToTheGraveyard, "gx-compile::routine::m1p_look"),
    (M::LookBottomMayBeSkipped, "gx-compile::routine::m1p_look"),
    (M::LookExileHidesResult, "gx-compile::routine::m1p_look"),
];
