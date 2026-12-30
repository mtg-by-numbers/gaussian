// group: PlaysHeard + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::plays_heard`: wrong engines of a land that is played or put (CR 305.1,
//! 305.4), and of an attack that is heard as a whole (CR 508.3a).

group! {
    PlaysHeard;
    /// "From anywhere other than your hand" hears a land from any zone (wrong, CR 305.1).
    LandPlayFromAnyZone,
    /// A land played while an ability resolves was put onto the battlefield (wrong, CR 305.4).
    PlayedLandIsPut,
    /// A land that comes back as a duration ends was played, since nothing caused it (wrong, CR 305.4, 610.3).
    UnplayedLandHasACause,
    /// "Plays a card" hears the cast of a copy of a card (wrong, CR 701.18b, 707.12).
    PlaysACopyOfACard,
    /// "Plays a card" hears a land only (wrong, CR 701.18b).
    PlaysACardIsALand,
    /// "Exactly two", or none left out, is that many or more (wrong, CR 508.3a).
    WholeAttackAtLeast,
    /// "This creature and another" counts this creature as the other (wrong, CR 508.3a).
    AttacksWithItself,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LandPlayFromAnyZone, "land-play-from-any-zone"),
    (M::PlayedLandIsPut, "played-land-is-put"),
    (M::UnplayedLandHasACause, "unplayed-land-has-a-cause"),
];

/// The toggle a wrong compile turns on in `gx_compile::toggle`; an engine point has none.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::PlaysACopyOfACard => Some("plays-a-copy-of-a-card"),
        M::PlaysACardIsALand => Some("plays-a-card-is-a-land"),
        M::WholeAttackAtLeast => Some("whole-attack-at-least"),
        M::AttacksWithItself => Some("attacks-with-itself"),
        M::LandPlayFromAnyZone | M::PlayedLandIsPut | M::UnplayedLandHasACause => None,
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
        M::PlayedLandIsPut,
        &["113.3c"],
        &["a-real-creature-does-not-hear-a-land-played-as-an-ability-resolves"],
    ),
    (
        M::UnplayedLandHasACause,
        &["603.2h"],
        &["a-real-creature-hears-a-land-that-comes-back-as-an-enchantment-leaves"],
    ),
    (
        M::PlaysACopyOfACard,
        &["707.12"],
        &[
            "a-real-enchantment-does-not-hear-the-cast-of-a-copy-of-a-card",
            "a-real-legend-does-not-hear-the-cast-of-a-copy-of-a-card",
            "a-real-artifact-stays-as-its-player-casts-a-copy-of-a-card",
            "a-real-creature-does-not-hear-the-cast-of-a-copy-of-a-card-from-exile",
            "a-real-enchantment-makes-its-token-though-a-copy-of-a-card-was-cast-from-exile",
        ],
    ),
    (
        M::PlaysACardIsALand,
        &["113.3c"],
        &[
            "a-real-artifact-is-sacrificed-as-its-player-casts-a-spell",
            "a-real-creature-exiles-a-card-at-its-end-step-and-makes-a-treasure-as-it-is-cast",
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
    (M::PlayedLandIsPut, "gx-core::trigger::cond"),
    (M::UnplayedLandHasACause, "gx-core::trigger::cond"),
    (M::PlaysACopyOfACard, "gx-front::lower::anyof"),
    (M::PlaysACardIsALand, "gx-front::lower::anyof"),
    (M::WholeAttackAtLeast, "gx-compile::layout"),
    (M::AttacksWithItself, "gx-front::lower::lanes"),
];
