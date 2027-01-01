// group: CascadeGiven + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cascade_given`: the wrong lowerings
//! (`gx_front::toggle`) of cascade given to the spells a player casts
//! (CR 702.85a, 702.85c), and of cascade or storm granted by a static over the stack's spells
//! (CR 702.40a, 113.10), of ripple (CR 702.60a), and of the counters of a card that is suspended or was not cast
//! from the hand (CR 702.62a, 614.1c), of what is tapped as it phases in (CR 610.4) and of a card that becomes
//! foretold (CR 702.143d).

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
    /// A keyword that a spell has under a condition is there without it (wrong, CR 113.6, 603.2).
    CastGrantConditionDropped,
    /// "The first spell you cast from anywhere but your hand" gives its keyword to one from the hand, too (wrong, CR 603.2).
    CastGrantFromTheHandToo,
    /// A card exiled with as many time counters as its mana value has one (wrong, CR 202.3, 122.1).
    ManaValueCountersReadOne,
    /// "If you didn't cast it from your hand" is read as "if you did" (wrong, CR 614.1c, 601.2a).
    NotCastFromIsCastFrom,
    /// Ripple casts any of the revealed cards (wrong, CR 702.60a: the same name as this spell).
    RippleCastsAnyName,
    /// Ripple casts one of the revealed cards at most (wrong, CR 702.60a: any of them).
    RippleCastsOne,
    /// Ripple leaves the cards it did not cast on top (wrong, CR 702.60a: they go to the bottom).
    RippleLeavesTheRestOnTop,
    /// A creature that is tapped as it phases in this way is not (wrong, CR 610.4).
    PhasedInThisWayUntapped,
    /// A card that becomes foretold is exiled and no more (wrong, CR 702.143d).
    BecomesForetoldDropped,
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
        &[
            "a-real-emblem-gives-storm-to-the-instants-its-owner-casts",
            "an-opponents-instant-gets-no-storm-from-a-grant-you-control",
        ],
    ),
    (
        M::CastGrantAnyCaster,
        &["702.60a"],
        &["a-real-artifact-gives-no-ripple-to-an-opponents-spell"],
    ),
    (
        M::CastGrantAnySpell,
        &["702.40a"],
        &[
            "a-creature-spell-gets-no-storm-from-an-instant-and-sorcery-grant",
            "a-real-emblem-gives-storm-to-the-instants-its-owner-casts",
        ],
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
        M::CastGrantFirstSinceItCame,
        &["702.144a"],
        &["a-real-creature-counts-the-spell-cast-from-elsewhere-before-it-came"],
    ),
    (
        M::CastGrantConditionDropped,
        &["702.85a"],
        &["a-real-spell-with-three-card-types-in-the-graveyard-has-no-cascade"],
    ),
    (
        M::CastGrantFromTheHandToo,
        &["702.144a"],
        &["a-real-creature-gives-demonstrate-to-the-first-spell-not-cast-from-the-hand"],
    ),
    (
        M::ManaValueCountersReadOne,
        &["702.62a"],
        &[
            "a-real-creature-that-hits-suspends-a-card-of-the-hand-for-its-mana-value",
            "a-real-spell-suspends-a-card-of-its-player-and-one-of-an-opponent",
        ],
    ),
    (
        M::NotCastFromIsCastFrom,
        &["614.1c"],
        &[
            "a-real-creature-cast-from-the-hand-enters-with-no-counters",
            "a-real-creature-not-cast-from-the-hand-enters-with-counters",
        ],
    ),
    (
        M::NotCastFromIsCastFrom,
        &["603.4"],
        &["a-real-creature-cast-from-the-hand-spares-its-player"],
    ),
    (
        M::NotCastFromIsCastFrom,
        &["400.7d"],
        &["a-real-creature-not-cast-from-the-hand-has-its-player-lose"],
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
    (
        M::PhasedInThisWayUntapped,
        &["610.4"],
        &["a-real-enchantment-phases-a-creature-out-until-it-leaves-and-taps-it-then"],
    ),
    (
        M::BecomesForetoldDropped,
        &["702.143d"],
        &[
            "a-real-creature-that-deals-damage-becomes-foretold",
            "a-real-borrowed-creature-that-deals-damage-is-foretold-for-its-owner",
        ],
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
    (M::CastGrantConditionDropped, "gx-front::lower::mech::kw3::cast_grant"),
    (M::CastGrantFromTheHandToo, "gx-front::lower::mech::kw3::cast_grant"),
    (M::ManaValueCountersReadOne, "gx-front::lower::effect_on"),
    (M::NotCastFromIsCastFrom, "gx-compile::routine::flow::row::cast"),
    (M::RippleCastsAnyName, "gx-front::lower::mech::kw3::cascade"),
    (M::RippleCastsOne, "gx-compile::effects::play"),
    (M::RippleLeavesTheRestOnTop, "gx-front::lower::mech::kw3::cascade"),
    (M::PhasedInThisWayUntapped, "gx-front::lower::effect_on"),
    (M::BecomesForetoldDropped, "gx-compile::routine::cast_permit"),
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
        M::CastGrantConditionDropped => "cast-grant-condition-dropped",
        M::CastGrantFromTheHandToo => "cast-grant-from-the-hand-too",
        M::ManaValueCountersReadOne => "mana-value-counters-read-one",
        M::NotCastFromIsCastFrom => "not-cast-from-is-cast-from",
        M::RippleCastsAnyName => "ripple-casts-any-name",
        M::RippleCastsOne => "ripple-casts-one",
        M::RippleLeavesTheRestOnTop => "ripple-leaves-the-rest-on-top",
        M::PhasedInThisWayUntapped => "phased-in-this-way-untapped",
        M::BecomesForetoldDropped => "becomes-foretold-dropped",
    }
}
