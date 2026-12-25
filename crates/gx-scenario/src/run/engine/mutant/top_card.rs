// group: TopCard + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::top_card`: the wrong compiles of the top card a player may
//! put somewhere or leave (CR 608.2d); debug builds only.

group! {
    TopCard;
    /// The top card that was not taken must go, though the player who looks may leave it (wrong, CR 608.2d).
    TopCardLeftIsForced,
    /// A card picked for the battlefield that cannot enter stays in the library (wrong, CR 303.4g).
    PickedCardNotEnteredStays,
}

/// The compile toggle each wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::TopCardLeftIsForced => "top-card-rest-forced",
        M::PickedCardNotEnteredStays => "picked-card-not-entered-stays",
    }
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

#[rustfmt::skip]
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TopCardLeftIsForced, &["701.20e"], &["a-real-top-card-not-taken-may-go-to-the-graveyard-or-stay"]),
    (M::PickedCardNotEnteredStays, &["701.20a", "401.4"], &["a-real-revealed-aura-with-nothing-to-enchant-goes-where-a-card-not-put-goes", "a-real-aura-looked-at-with-nothing-to-enchant-goes-under-with-the-rest"]),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TopCardLeftIsForced, "gx-compile::routine::m1p_look"),
    (M::PickedCardNotEnteredStays, "gx-compile::routine::m1p_look"),
];
