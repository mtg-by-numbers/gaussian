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
}

/// The compile toggle each wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::BlockExtraIsTheTotal => "block-extra-is-the-total",
        M::AnyNumberIsOneMore => "block-any-number-is-one-more",
        M::BlockExtraEffectDropped => "block-extra-effect-dropped",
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
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BlockExtraIsTheTotal, "gx-compile::combat"),
    (M::AnyNumberIsOneMore, "gx-compile::combat"),
    (M::BlockExtraEffectDropped, "gx-compile::combat"),
];
