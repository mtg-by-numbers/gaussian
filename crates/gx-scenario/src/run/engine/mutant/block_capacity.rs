// group: BlockCapacity + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::block_capacity`: the wrong compiles of how many creatures
//! a creature can block (CR 509.1a); debug builds only.

group! {
    BlockCapacity;
    /// "Can block an additional creature" is all it can block: no second one (wrong, CR 509.1a).
    BlockExtraIsTheTotal,
    /// "Can block any number of creatures" allows one more (wrong, CR 509.1a).
    AnyNumberIsOneMore,
    /// "Can block an additional creature this turn" from an effect allows nothing (wrong, CR
    /// 509.1a, 611.2a).
    BlockExtraEffectDropped,
    /// "As though they didn't have swampwalk" is read as landwalk of every kind (wrong, CR 609.4, 702.14c).
    OneLandwalkIsEvery,
    /// A combat rule for the creatures that pass a test is one for every creature (wrong, CR 508.1c, 509.1b).
    CombatGroupIsEveryCreature,
    /// Who has as many of something has more of it (wrong, CR 508.1c, 509.1b).
    AsManyIsMore,
    /// "Can't be blocked unless" the defending player has something is "as long as" they have it
    /// (wrong, CR 509.1b).
    BlockedUnlessReadAsIf,
}

/// The compile toggle each wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::BlockExtraIsTheTotal => "block-extra-is-the-total",
        M::AnyNumberIsOneMore => "block-any-number-is-one-more",
        M::BlockExtraEffectDropped => "block-extra-effect-dropped",
        M::OneLandwalkIsEvery => "one-landwalk-is-every",
        M::CombatGroupIsEveryCreature => "combat-group-is-every-creature",
        M::AsManyIsMore => "quality-tie-is-more",
        M::BlockedUnlessReadAsIf => "blocked-unless-read-as-if",
    }
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong compile, its CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BlockExtraIsTheTotal,
        &["509.1a"],
        &[
            "a-real-creature-blocks-two-attackers-and-not-a-third",
            "a-real-equipment-lets-its-bearer-block-one-more",
            "a-real-enchantment-adds-to-what-a-creature-can-block",
        ],
    ),
    (
        M::AnyNumberIsOneMore,
        &["509.1a"],
        &["a-real-creature-blocks-every-attacker"],
    ),
    (
        M::BlockExtraEffectDropped,
        &["509.1a"],
        &[
            "a-real-spell-lets-its-target-block-every-attacker",
            "a-real-ability-used-twice-lets-its-creature-block-three",
        ],
    ),
    (
        M::OneLandwalkIsEvery,
        &["609.4"],
        &["a-real-gate-lets-swampwalkers-be-blocked-and-no-other-walker"],
    ),
    (
        M::CombatGroupIsEveryCreature,
        &["508.1c", "509.1a", "509.1b"],
        &[
            "a-real-creature-with-a-counter-is-blocked-by-one-and-its-neighbour-by-two",
            "a-real-creature-with-any-counter-is-blocked-by-one-while-it-has-it",
            "a-real-creature-with-a-counter-blocks-one-more",
            "a-real-enchanted-creature-is-blocked-by-defenders-alone",
            "a-real-creature-enchanted-by-its-foe-attacks-another",
            "a-real-token-named-by-a-permanent-does-not-attack-its-controller",
        ],
    ),
    (
        M::AsManyIsMore,
        &["508.1c", "509.1b"],
        &[
            "a-real-creature-attacks-only-a-player-with-fewer-creatures",
            "real-creatures-block-only-with-more-creatures-than-the-attacking-player",
            "a-real-creature-attacks-and-blocks-by-lands",
        ],
    ),
    (
        M::BlockedUnlessReadAsIf,
        &["509.1b"],
        &["a-real-creature-is-blocked-only-by-a-player-with-three-of-a-kind"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BlockExtraIsTheTotal, "gx-compile::combat"),
    (M::AnyNumberIsOneMore, "gx-compile::combat"),
    (M::BlockExtraEffectDropped, "gx-compile::combat"),
    (M::OneLandwalkIsEvery, "gx-compile::combat"),
    (M::CombatGroupIsEveryCreature, "gx-compile::combat"),
    (M::AsManyIsMore, "gx-compile::layout"),
    (M::BlockedUnlessReadAsIf, "gx-compile::combat"),
];
