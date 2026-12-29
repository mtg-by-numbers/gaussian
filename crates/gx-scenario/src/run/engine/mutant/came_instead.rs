// group: CameInstead + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::came_instead`: wrong engines for what enters otherwise than it would (CR
//! 614.1): from exile, with counters for the creature its cost returned, or tapped and attacking. Two wrong compiles
//! behind a branch each ([`toggle`]), and engine points.

group! {
    CameInstead;
    /// The mana value of the creature that the cost returned is not written (CR 608.2h).
    ReturnedCreatureUnrecorded,
    /// "From exile" is from anywhere (CR 614.1a).
    FromAnywhereForFromExile,
    /// A spell that was cast from exile comes from the stack alone (CR 601.2a).
    CastFromExileIsNotFromExile,
    /// What enters tapped and attacking attacks nothing (CR 508.4).
    EntersTappedAndIdle,
    /// It attacks the first defender, and nobody is asked (CR 508.4).
    AttacksTheFirstDefender,
    /// What another effect says it attacks is chosen anew (CR 508.4).
    SaidAttackChosenAnew,
}

/// The `gx_state::mutant::on` name of each engine point.
pub const POINTS: &[(M, &str)] = &[
    (M::CastFromExileIsNotFromExile, "cast-from-exile-is-not-from-exile"),
    (M::EntersTappedAndIdle, "enters-tapped-and-idle"),
    (M::AttacksTheFirstDefender, "entering-attacker-takes-the-first"),
    (M::SaidAttackChosenAnew, "said-attack-chosen-anew"),
];

/// None is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// The CR ids and the scenarios each must fail on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ReturnedCreatureUnrecorded, &["614.1c"], &["a-real-spider-enters-with-the-mana-value-of-the-creature-its-cost-returned"]),
    (M::FromAnywhereForFromExile, &["614.1a"], &["a-real-creature-cast-from-a-hand-is-not-shuffled-away"]),
    (M::CastFromExileIsNotFromExile, &["614.1a"], &["a-real-creature-cast-from-exile-is-shuffled-into-its-owners-library"]),
    (M::EntersTappedAndIdle, &["508.4"], &["a-real-creature-enters-attacking-the-planeswalker-its-controller-chooses", "a-real-creature-that-enters-attacking-has-one-player-to-attack"]),
    (M::AttacksTheFirstDefender, &["508.4"], &["a-real-creature-enters-attacking-the-planeswalker-its-controller-chooses", "two-real-tokens-that-enter-attacking-are-each-asked-for"]),
    (M::SaidAttackChosenAnew, &["508.4"], &["a-real-token-that-is-said-to-attack-a-player-is-asked-for-nothing"]),
];

/// The module each breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ReturnedCreatureUnrecorded, "gx-compile::layout::paid"),
    (M::FromAnywhereForFromExile, "gx-compile::replace::entering"),
    (M::CastFromExileIsNotFromExile, "gx-core::replace::qual"),
    (M::EntersTappedAndIdle, "gx-core::act::joins"),
    (M::AttacksTheFirstDefender, "gx-core::control::replace::entry"),
    (M::SaidAttackChosenAnew, "gx-core::act::joins"),
];

/// The branch a wrong compile turns on; an engine point has none.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::ReturnedCreatureUnrecorded => Some("returned-creature-unrecorded"),
        M::FromAnywhereForFromExile => Some("from-exile-is-from-anywhere"),
        _ => None,
    }
}
