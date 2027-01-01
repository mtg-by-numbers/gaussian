// group: MayBecame + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::may_became`: the wrong compiles of "you may
//! exile it" for the card the trigger's source became (CR 608.2d, 400.7e), each a
//! `toggle::on("name")` branch in `gx-compile::routine::flow::may` or `pay_object`
//! ([`toggle`] names it), turned on while the scenario's `oracle` card table is built.

group! {
    MayBecame;
    /// The question is asked though no card the source became is left in the
    /// zone its event named (wrong, CR 608.2d).
    MayBecameAsks,
    /// "You may exile it. If you do" looks for the card the source became in the graveyard of the
    /// player asked, so another player's creature is never exiled (wrong, CR 404.1).
    BecameExiledFromOwnYard,
    /// The same payment reads as made whatever the answer was (wrong, CR 608.2c).
    BecameExileAlwaysPaid,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems that must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MayBecameAsks,
        &["608.2d", "400.7e"],
        &[
            "a-may-exile-it-is-not-asked-again-for-a-card-already-exiled",
            "a-real-card-that-left-its-graveyard-is-not-asked-about",
            "a-real-attacker-that-left-the-battlefield-is-not-asked-about",
            "a-creature-that-left-its-owners-graveyard-is-not-asked-about",
            "a-real-discarded-card-that-was-exiled-instead-is-not-asked-about",
            "a-real-discarded-card-exiled-in-answer-is-not-asked-about",
            "a-real-card-exiled-from-its-graveyard-in-answer-is-not-asked-about",
            "a-real-blocked-creature-that-died-is-not-asked-about",
            "a-return-at-the-next-end-step-that-may-happen-is-asked-for-then",
            "a-real-dead-creature-exiled-before-the-end-step-is-not-asked-about",
            "a-real-dead-creature-exiled-in-answer-is-not-asked-about-by-the-treefolk",
            "one-of-a-soulbond-pair-exiled-in-answer-is-not-asked-about",
            "an-opponents-dead-creature-put-once-a-turn-exiled-in-answer-is-not-asked-about",
            "a-beast-of-either-face-exiled-in-answer-is-not-asked-about",
            "a-real-dead-creature-exiled-in-answer-to-the-end-step-ability-is-not-asked-about",
            "a-card-put-into-the-graveyard-from-the-library-exiled-in-answer-is-not-asked-about",
            "an-equipment-in-the-graveyard-exiled-in-answer-is-not-asked-about",
            "an-opponents-dead-creature-exiled-in-answer-is-not-asked-about",
            "a-graveyard-card-at-the-second-creature-spell-exiled-in-answer-is-not-asked-about",
            "a-graveyard-card-at-a-planeswalker-spell-exiled-in-answer-is-not-asked-about",
            "a-graveyard-card-at-a-dragon-exiled-in-answer-is-not-asked-about",
            "a-real-dead-commander-in-the-command-zone-is-not-asked-about",
            "a-real-dead-creature-exiled-in-answer-leaves-nothing-to-copy",
        ],
    ),
    (
        M::BecameExiledFromOwnYard,
        &["400.7e", "406.2"],
        &[
            "a-creature-owned-by-another-is-exiled-by-the-player-who-controlled-it",
            "a-creature-owned-by-another-kept-in-its-graveyard-gives-nothing",
            "exiling-another-players-creature-searches-your-own-library",
            "exiling-another-players-creature-shuffles-only-your-own-creature-cards",
        ],
    ),
    (
        M::BecameExileAlwaysPaid,
        &["400.7e"],
        &["a-creature-owned-by-another-kept-in-its-graveyard-gives-nothing"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MayBecameAsks, "gx-compile::routine::flow::may"),
    (M::BecameExiledFromOwnYard, "gx-compile::routine::pay_object"),
    (M::BecameExileAlwaysPaid, "gx-compile::routine::pay_object"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::MayBecameAsks => "may-became-asks",
        M::BecameExiledFromOwnYard => "became-exiled-from-own-graveyard",
        M::BecameExileAlwaysPaid => "became-exile-always-paid",
    }
}
