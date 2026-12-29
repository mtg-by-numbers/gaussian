// group: CascadeGiven + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cascade_given`: the wrong lowerings
//! (`gx_front::toggle`) of cascade given to the spells a player casts
//! (CR 702.85a, 702.85c), and of cascade or storm granted by a static over the stack's spells
//! (CR 702.40a, 113.10), and of ripple (CR 702.60a).

group! {
    CascadeGiven;
    /// A static that gives cascade twice lowers to one cast trigger (wrong,
    /// CR 702.85c: each instance triggers on its own).
    CascadeGivenOnce,
    /// Cascade given to the first spell from exile each turn is given to each of them (wrong, CR 603.2).
    CascadeGivenToEverySpell,
    /// A granted cascade, storm or ripple triggers on every player's casts (wrong, CR 702.40a: "you cast").
    CastGrantAnyCaster,
    /// A granted cascade or storm ignores the static's spell filter (wrong, CR 613.1f).
    CastGrantAnySpell,
    /// The first cast since the permanent came is the first of the turn (wrong, CR 603.2: casts before it count).
    CastGrantFirstSinceItCame,
    /// "Spells you cast from your hand this turn gain cascade" gives it to a spell from any zone (wrong, CR 702.85a, 611.2c).
    TurnCascadeFromAnywhere,
    /// Ripple casts any of the revealed cards (wrong, CR 702.60a: the same name as this spell).
    RippleCastsAnyName,
    /// Ripple casts one of the revealed cards at most (wrong, CR 702.60a: any of them).
    RippleCastsOne,
    /// Ripple leaves the cards it did not cast on top (wrong, CR 702.60a: they go to the bottom).
    RippleLeavesTheRestOnTop,
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CascadeGivenOnce,
        &["702.85c"],
        &[
            "a-real-cascade-given-to-big-colourless-spells-triggers-twice",
            "a-real-countered-spell-given-cascade-still-triggers-twice",
        ],
    ),
    (
        M::CascadeGivenToEverySpell,
        &["702.85a"],
        &[
            "a-real-creature-gives-cascade-to-the-first-spell-from-exile-each-turn",
            "a-real-creature-gives-no-cascade-after-a-spell-cast-from-exile-before-it-came",
            "the-first-spell-from-exile-that-is-given-cascade-is-heard-as-one-with-cascade",
        ],
    ),
    (
        M::CastGrantAnyCaster,
        &["702.40a"],
        &["an-opponents-instant-gets-no-storm-from-a-grant-you-control"],
    ),
    (
        M::CastGrantAnyCaster,
        &["702.60a"],
        &["a-real-artifact-gives-no-ripple-to-an-opponents-spell"],
    ),
    (
        M::CastGrantAnySpell,
        &["702.40a"],
        &["a-creature-spell-gets-no-storm-from-an-instant-and-sorcery-grant"],
    ),
    (
        M::CastGrantAnySpell,
        &["702.85a"],
        &["a-non-sliver-spell-gets-no-cascade-from-a-sliver-spell-grant"],
    ),
    (
        M::CastGrantAnyCaster,
        &["702.85a"],
        &["a-real-enchantment-gives-cascade-to-its-controllers-first-spell-of-the-turn"],
    ),
    (
        M::CastGrantFirstSinceItCame,
        &["702.85a"],
        &["a-real-enchantment-gives-no-cascade-in-the-turn-it-was-itself-cast"],
    ),
    (
        M::CastGrantAnyCaster,
        &["702.144a"],
        &["a-real-creature-gives-demonstrate-to-the-first-nonlegendary-creature-spell", "a-real-creature-gives-demonstrate-to-each-creature-spell-its-controller-casts"],
    ),
    (
        M::CastGrantAnySpell,
        &["702.144a"],
        &["a-real-creature-gives-demonstrate-to-the-first-nonlegendary-creature-spell", "a-real-creature-gives-demonstrate-to-each-creature-spell-its-controller-casts"],
    ),
    (
        M::CastGrantFirstSinceItCame,
        &["702.144a"],
        &["a-real-creature-gives-no-demonstrate-after-a-first-spell-cast-before-it-came"],
    ),
    (
        M::TurnCascadeFromAnywhere,
        &["702.85a"],
        &["a-real-combat-hit-gives-cascade-to-the-spells-cast-from-hand-this-turn"],
    ),
    (
        M::RippleCastsAnyName,
        &["702.60a"],
        &["a-real-ripple-casts-both-copies-and-puts-the-others-on-the-bottom-in-order"],
    ),
    (
        M::RippleCastsOne,
        &["702.60a"],
        &["a-real-ripple-casts-both-copies-and-puts-the-others-on-the-bottom-in-order"],
    ),
    (
        M::RippleLeavesTheRestOnTop,
        &["702.60a"],
        &["a-real-ripple-casts-both-copies-and-puts-the-others-on-the-bottom-in-order"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CascadeGivenOnce, "gx-front::lower::mech::kw3::cascade_given"),
    (M::CascadeGivenToEverySpell, "gx-front::lower::mech::kw3::cascade_given"),
    (M::CastGrantAnyCaster, "gx-front::lower::mech::kw3::cast_grant"),
    (M::CastGrantAnySpell, "gx-front::lower::mech::kw3::cast_grant"),
    (M::CastGrantFirstSinceItCame, "gx-front::lower::mech::kw3::cast_grant"),
    (M::TurnCascadeFromAnywhere, "gx-front::lower::mech::kw3::cast_grant"),
    (M::RippleCastsAnyName, "gx-front::lower::mech::kw3::cascade"),
    (M::RippleCastsOne, "gx-compile::effects::play"),
    (M::RippleLeavesTheRestOnTop, "gx-front::lower::mech::kw3::cascade"),
];

/// The wrong-lowering toggle a variant turns on while the oracle card table is
/// built.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::CascadeGivenOnce => "cascade-given-once",
        M::CascadeGivenToEverySpell => "cascade-given-to-every-spell",
        M::CastGrantAnyCaster => "cast-grant-any-caster",
        M::CastGrantAnySpell => "cast-grant-any-spell",
        M::CastGrantFirstSinceItCame => "cast-grant-first-since-it-came",
        M::TurnCascadeFromAnywhere => "turn-cascade-from-anywhere",
        M::RippleCastsAnyName => "ripple-casts-any-name",
        M::RippleCastsOne => "ripple-casts-one",
        M::RippleLeavesTheRestOnTop => "ripple-leaves-the-rest-on-top",
    }
}
