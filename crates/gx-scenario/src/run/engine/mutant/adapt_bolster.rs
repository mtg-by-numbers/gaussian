// group: AdaptBolster + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::adapt_bolster`: the wrong engines of adapt
//! (CR 701.46a), bolster (CR 701.39a), the least of a characteristic and "more
//! life than an opponent". Each is a wrong lowering or compile behind
//! `toggle::on("name")` ([`toggle`] names it); debug builds only.

group! {
    AdaptBolster;
    /// A permanent that has +1/+1 counters adapts again (wrong,
    /// CR 701.46a).
    AdaptAlwaysPuts,
    /// A counter of any kind stops an adapt (wrong,
    /// CR 701.46a).
    AdaptStoppedByAnyCounter,
    /// Any creature the player controls may be chosen (wrong,
    /// CR 701.39a).
    BolsterAnyCreature,
    /// The least power decides, not the least toughness (wrong,
    /// CR 701.39a).
    BolsterByPower,
    /// The least toughness is looked for among every player's creatures (wrong,
    /// CR 701.39a).
    BolsterLeastOfAll,
    /// The least power among creatures is read as the greatest (wrong,
    /// CR 208.1).
    LeastIsGreatest,
    /// The greatest power among creatures is 0 when each is below 0 (wrong,
    /// CR 107.1b).
    GreatestCountsFromZero,
    /// A noncreature permanent has power and toughness 0 (CR 208.3).
    NoncreatureHasPowerZero,
    /// "More life than an opponent" holds when an opponent has more (wrong,
    /// CR 102.3).
    MoreLifeReadAsLess,
}

/// The toggle name a wrong lowering turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::AdaptAlwaysPuts => "adapt-always-puts-counters",
        M::AdaptStoppedByAnyCounter => "adapt-stopped-by-any-counter",
        M::BolsterAnyCreature => "bolster-any-creature",
        M::BolsterByPower => "bolster-by-power",
        M::BolsterLeastOfAll => "bolster-least-of-all-creatures",
        M::LeastIsGreatest => "least-read-as-greatest",
        M::GreatestCountsFromZero => "greatest-power-counts-from-zero",
        M::NoncreatureHasPowerZero => "noncreature-permanent-has-power-zero",
        M::MoreLifeReadAsLess => "more-life-read-as-less",
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::AdaptAlwaysPuts, &["701.46a"], &["a-real-adapt-that-finds-counters-does-nothing"]),
    (M::AdaptStoppedByAnyCounter, &["701.46a"], &["a-real-adapt-looks-only-for-its-own-kind-of-counter"]),
    (M::BolsterAnyCreature, &["701.39a"], &["a-real-bolster-with-a-tie-lets-you-choose-as-it-resolves"]),
    (M::BolsterByPower, &["701.39a"], &["a-real-bolster-picks-the-least-toughness-you-control"]),
    (M::BolsterLeastOfAll, &["701.39a"], &["a-real-bolster-picks-the-least-toughness-you-control"]),
    (M::LeastIsGreatest, &["208.1"], &["a-real-spell-destroys-only-a-creature-with-the-least-power"]),
    (M::GreatestCountsFromZero, &["107.1b"], &["a-real-greatest-power-may-be-below-zero", "a-real-trigger-knows-an-opponents-greatest-power-below-zero"]),
    (M::MoreLifeReadAsLess, &["102.3"], &["a-real-spell-asks-whether-you-have-more-life-than-an-opponent"]),
    (M::LeastIsGreatest, &["701.21a"], &["a-real-edict-for-the-least-power-offers-only-those-tied-for-it"]),
    (M::NoncreatureHasPowerZero, &["208.3"], &["a-real-enchantment-is-not-the-creature-with-the-greatest-power"]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AdaptAlwaysPuts, "gx-front::lower::keyword_act::adapt"),
    (M::AdaptStoppedByAnyCounter, "gx-front::lower::keyword_act::adapt"),
    (M::BolsterAnyCreature, "gx-front::lower::keyword_act::adapt"),
    (M::BolsterByPower, "gx-front::lower::keyword_act::adapt"),
    (M::BolsterLeastOfAll, "gx-front::lower::keyword_act::adapt"),
    (M::LeastIsGreatest, "gx-compile::routine::arith"),
    (M::GreatestCountsFromZero, "gx-compile::routine::arith"),
    (M::NoncreatureHasPowerZero, "gx-compile::routine::guards"),
    (M::MoreLifeReadAsLess, "gx-front::lower::mostlife"),
];
