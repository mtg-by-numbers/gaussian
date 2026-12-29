// group: PlaysHeard + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::plays_heard`: wrong engines of a land that is played or put (CR 305.1,
//! 305.4), and of an attack that is heard as a whole (CR 508.3a).

group! {
    PlaysHeard;
    /// "From anywhere other than your hand" hears a land from any zone (wrong, CR 305.1).
    LandPlayFromAnyZone,
    /// "Exactly two", or none left out, is that many or more (wrong, CR 508.3a).
    WholeAttackAtLeast,
    /// "This creature and another" counts this creature as the other (wrong, CR 508.3a).
    AttacksWithItself,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LandPlayFromAnyZone, "land-play-from-any-zone"),
];

/// The toggle a wrong compile turns on in `gx_compile::toggle`; an engine point has none.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::WholeAttackAtLeast => Some("whole-attack-at-least"),
        M::AttacksWithItself => Some("attacks-with-itself"),
        M::LandPlayFromAnyZone => None,
    }
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LandPlayFromAnyZone,
        &["113.3c"],
        &[
            "a-real-enchantment-does-not-hear-a-land-played-from-the-hand",
            "a-real-creature-does-not-hear-a-land-played-from-the-graveyard-as-from-exile",
        ],
    ),
    (
        M::WholeAttackAtLeast,
        &["508.3d"],
        &[
            "a-real-creature-does-not-transform-as-its-player-attacks-with-three",
            "a-real-aura-does-not-pump-as-a-creature-stays-out-of-the-attack",
        ],
    ),
    (
        M::AttacksWithItself,
        &["508.3d"],
        &["a-real-creature-does-not-draw-as-it-attacks-with-a-creature-that-is-not-legendary"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LandPlayFromAnyZone, "gx-core::trigger::program"),
    (M::WholeAttackAtLeast, "gx-compile::layout"),
    (M::AttacksWithItself, "gx-front::lower::lanes"),
];
