// group: RevealUntil + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::reveal_until`: the wrong engines of "reveal
//! cards from the top of a library until one passes" (CR 701.20a) where the
//! library, the found card's place and the others' place are read apart. Each is a
//! wrong lowering behind `toggle::on("name")` ([`toggle`] names it); debug builds
//! only.

group! {
    RevealUntil;
    /// The top card is the found one, whatever it is (wrong,
    /// CR 701.20a).
    TakesTheTopCard,
    /// Your library is searched where another player's is named (wrong,
    /// CR 701.20a).
    ReadsYourLibrary,
    /// The found card enters under you where its owner is named, and the other way round (wrong,
    /// CR 110.2a).
    UnderTheOtherPlayer,
    /// The other cards stay where they are (wrong,
    /// CR 701.20b).
    RestStaysOnTop,
    /// The cards go to the bottom in a random order, and nobody is asked (wrong,
    /// CR 401.4).
    RestInARandomOrder,
    /// The found card's mana value is 0 once it has moved (wrong,
    /// CR 608.2h).
    FoundValueLost,
}

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::TakesTheTopCard => "reveal-until-takes-the-top-card",
        M::ReadsYourLibrary => "reveal-until-reads-your-library",
        M::UnderTheOtherPlayer => "reveal-until-under-the-other-player",
        M::RestStaysOnTop => "reveal-until-rest-stays-on-top",
        M::RestInARandomOrder => "reveal-until-rest-in-a-random-order",
        M::FoundValueLost => "reveal-until-found-value-lost",
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TakesTheTopCard, &["701.20b"], &["a-real-reveal-until-a-basic-land-takes-it-and-buries-the-rest"]),
    (M::ReadsYourLibrary, &["110.2a"], &["a-real-curse-puts-the-found-creature-under-its-own-controller"]),
    (M::UnderTheOtherPlayer, &["110.2a"], &["a-real-curse-puts-the-found-creature-under-its-own-controller"]),
    (M::UnderTheOtherPlayer, &["701.24a"], &["a-real-reveal-until-from-the-library-of-the-exiled-creatures-controller"]),
    (M::RestStaysOnTop, &["701.20b"], &["a-real-reveal-until-a-basic-land-takes-it-and-buries-the-rest"]),
    (M::RestStaysOnTop, &["701.20b"], &["a-real-reveal-until-a-white-card-exiles-the-others"]),
    (M::RestInARandomOrder, &["401.4"], &["a-real-reveal-until-after-a-creature-goes-under-its-owners-library"]),
    (M::FoundValueLost, &["401.4"], &["a-real-reveal-until-deals-the-found-cards-mana-value-and-orders-the-bottom"]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TakesTheTopCard, "gx-front::lower::library::until"),
    (M::ReadsYourLibrary, "gx-front::lower::library::until"),
    (M::UnderTheOtherPlayer, "gx-front::lower::library::until"),
    (M::RestStaysOnTop, "gx-front::lower::library::until"),
    (M::RestInARandomOrder, "gx-front::lower::library::until"),
    (M::FoundValueLost, "gx-front::lower::library::until"),
];
