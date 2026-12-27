// group: CastFromCond + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::cast_from_cond`: the wrong compile
//! (`toggle::on`, [`toggle`]) and the engine point ([`POINTS`]) for "if you
//! cast it (from your hand)" (CR 601.2a, 603.4).

group! {
    CastFromCond;
    /// A cast-from test compiles as "was cast from anywhere": a spell cast
    /// from a hand passes "if it was cast from a graveyard" (wrong, CR 601.2a).
    CastFromAnyZone,
    /// The trigger row's cast-from test holds for an object that was put onto
    /// the battlefield, not cast (wrong, CR 400.7, 601.2a).
    CastTestTrueWhenPut,
    /// A negated caster-hand source test drops the "was cast" guard, so an
    /// uncast spell copy on the stack passes "cast from anywhere other than
    /// your hand" (wrong, CR 707.10, 601.2a).
    NotCastFromHandAcceptsCopy,
    /// "If you've cast another spell this turn" counts the spell that asks
    /// (wrong, CR 608.2h, 601.2i).
    AnotherCastCountsItself,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::CastTestTrueWhenPut, "cast-test-true-when-put")];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CastFromAnyZone,
        &["601", "608", "601.2a"],
        &[
            "a-real-spell-asking-if-it-was-cast-from-a-graveyard-makes-the-smaller-effect-from-hand",
            "a-real-sorcery-cast-from-graveyard-gives-its-token-a-counter-and-from-hand-does-not",
            "a-real-counter-only-for-a-spell-from-the-graveyard-goes-on-the-token-just-made",
        ],
    ),
    (
        M::CastTestTrueWhenPut,
        &["603"],
        &["a-real-enters-trigger-asking-if-you-cast-it-from-your-hand-ignores-a-creature-put-there"],
    ),
    (
        M::NotCastFromHandAcceptsCopy,
        &["601", "707"],
        &["a-copy-of-a-real-sorcery-is-not-cast-from-outside-hand"],
    ),
    (
        M::AnotherCastCountsItself,
        &["608.2h"],
        &[
            "a-real-spell-does-not-count-itself-among-the-spells-cast-this-turn",
            "a-copy-of-a-real-spell-counts-the-spell-it-copies-as-another-one-cast",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CastFromAnyZone, "gx-compile::routine::flow::row::cast"),
    (M::CastTestTrueWhenPut, "gx-core::trigger::cond"),
    (M::NotCastFromHandAcceptsCopy, "gx-front::lower::flow"),
    (M::AnotherCastCountsItself, "gx-compile::routine::m1p::history"),
];

/// The wrong-compile toggle a variant turns on while the oracle card table is
/// built (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::CastFromAnyZone => Some("cast-from-any-zone"),
        M::CastTestTrueWhenPut => None,
        M::NotCastFromHandAcceptsCopy => Some("not-cast-from-hand-accepts-copy"),
        M::AnotherCastCountsItself => Some("another-cast-counts-itself"),
    }
}
