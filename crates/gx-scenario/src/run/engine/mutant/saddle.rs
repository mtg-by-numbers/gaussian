// group: Saddle + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::saddle`: the wrong compiles of saddle (CR 702.171) and of
//! the top card a player may put somewhere or leave (CR 608.2d); debug builds only.

group! {
    Saddle;
    /// A saddle ability resolves and marks nothing (wrong, CR 702.171b).
    MountStaysUnsaddled,
    /// A saddle ability may be activated at any time (wrong, CR 702.171a).
    SaddledAtAnyTime,
    /// A creature's crewing bonus counts to saddle (wrong, CR 702.171a).
    CrewBonusSaddles,
    /// The top card that was not taken must go, though the player who looks may leave it (wrong, CR 608.2d).
    TopCardLeftIsForced,
    /// A card picked for the battlefield that cannot enter stays in the library (wrong, CR 303.4g).
    PickedCardNotEnteredStays,
}

/// The compile toggle each wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::MountStaysUnsaddled => "saddle-undesignated",
        M::SaddledAtAnyTime => "saddle-any-time",
        M::CrewBonusSaddles => "saddle-takes-crew-bonus",
        M::TopCardLeftIsForced => "top-card-rest-forced",
        M::PickedCardNotEnteredStays => "picked-card-not-entered-stays",
    }
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

#[rustfmt::skip]
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::MountStaysUnsaddled, &["702.171b"], &["a-real-mount-saddled-triggers-as-it-attacks-that-turn-only", "a-real-artifact-saddles-a-target-mount"]),
    (M::SaddledAtAnyTime, &["702.171a"], &["a-real-saddle-ability-is-offered-only-at-sorcery-timing"]),
    (M::CrewBonusSaddles, &["702.171a"], &["a-real-crewing-bonus-does-not-count-to-saddle"]),
    (M::TopCardLeftIsForced, &["701.20e"], &["a-real-top-card-not-taken-may-go-to-the-graveyard-or-stay"]),
    (M::PickedCardNotEnteredStays, &["303.4g"], &["a-real-revealed-aura-with-nothing-to-enchant-goes-where-a-card-not-put-goes"]),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MountStaysUnsaddled, "gx-compile::routine::keyword_act"),
    (M::SaddledAtAnyTime, "gx-front::lower::mech::saddle"),
    (M::CrewBonusSaddles, "gx-compile::layout::parts::legs"),
    (M::TopCardLeftIsForced, "gx-compile::routine::m1p_look"),
    (M::PickedCardNotEnteredStays, "gx-compile::routine::m1p_look"),
];
