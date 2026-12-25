// group: Empower + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::empower`: the wrong engines of the keyword
//! action of CR 701.71. Each is a wrong lowering behind `toggle::on("name")`
//! ([`toggle`] names it); debug builds only.

group! {
    Empower;
    /// A token is made though the player controls one already (wrong,
    /// CR 701.71a).
    AlwaysMakesAToken,
    /// Any planeswalker the player controls counts as the token and may get the counters (wrong,
    /// CR 701.71a).
    ChoosesAnyPlaneswalker,
    /// The token enters with the counters, and none are put on it (wrong,
    /// CR 701.71a).
    EntersWithItsCounters,
    /// State-based actions are checked before the counters are put, so a new token is lost (wrong,
    /// CR 701.71a).
    LostBeforeItsCounters,
    /// One counter is put, whatever the number (wrong,
    /// CR 701.71a).
    OneCounter,
    /// The token has no abilities (wrong,
    /// CR 606.3).
    NoAbilities,
}

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::AlwaysMakesAToken => "empower-always-makes-a-token",
        M::ChoosesAnyPlaneswalker => "empower-chooses-any-planeswalker",
        M::EntersWithItsCounters => "empower-token-enters-with-its-counters",
        M::LostBeforeItsCounters => "empower-token-lost-before-its-counters",
        M::OneCounter => "empower-one-counter",
        M::NoAbilities => "empower-token-has-no-abilities",
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::AlwaysMakesAToken, &["701.71a"], &["a-real-empower-grows-the-token-you-control"]),
    (M::ChoosesAnyPlaneswalker, &["701.71a"], &["a-real-empower-makes-a-token-beside-others-that-are-not-yours-or-not-tokens"]),
    (M::ChoosesAnyPlaneswalker, &["701.71a"], &["a-real-empower-lets-you-choose-among-the-tokens-you-control"]),
    (M::EntersWithItsCounters, &["701.71a"], &["a-real-empower-of-two-tokens-made-at-once-loses-the-one-not-chosen"]),
    (M::LostBeforeItsCounters, &["701.71a"], &["a-real-empower-makes-the-token-and-puts-the-counters-on-it"]),
    (M::OneCounter, &["701.71a"], &["a-real-empower-counts-as-it-resolves"]),
    (
        M::NoAbilities,
        &["701.71a"],
        &["a-real-empower-makes-the-token-and-puts-the-counters-on-it"],
    ),
    (
        M::NoAbilities,
        &["606.6"],
        &["a-real-empowered-token-cannot-pay-more-loyalty-than-it-has"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AlwaysMakesAToken, "gx-front::lower::keyword_act::empower"),
    (M::ChoosesAnyPlaneswalker, "gx-front::lower::keyword_act::empower"),
    (M::EntersWithItsCounters, "gx-front::lower::keyword_act::empower"),
    (M::LostBeforeItsCounters, "gx-front::lower::keyword_act::empower"),
    (M::OneCounter, "gx-front::lower::keyword_act::empower"),
    (M::NoAbilities, "gx-front::lower::keyword_act::empower"),
];
