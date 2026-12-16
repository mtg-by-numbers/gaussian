// group: Curse + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::curse`: wrong engines of an Aura that
//! enchants a player (CR 303.4, 702.5d, 704.5m, 800.4a): two engine points,
//! one in `gx-core::trigger::program` and one in `gx-view::sba_cand::attach`.

group! {
    Curse;
    /// "The upkeep of enchanted player" fires in the Aura's controller's
    /// upkeep instead (wrong, CR 303.4, 603.2).
    EnchantedPlayerIsController,
    /// An Aura on a player who has left the game stays on the battlefield
    /// (wrong, CR 704.5m, 800.4a).
    CurseStaysAfterPlayerLeaves,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EnchantedPlayerIsController, "enchanted-player-is-controller"),
    (M::CurseStaysAfterPlayerLeaves, "curse-stays-after-player-leaves"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EnchantedPlayerIsController,
        &["702.5d"],
        &[
            "a-curse-cast-on-an-opponent-acts-only-in-that-players-upkeep",
            "a-curse-reacts-only-to-the-enchanted-player-drawing",
        ],
    ),
    (
        M::CurseStaysAfterPlayerLeaves,
        &["704.5m"],
        &["a-curse-on-a-player-who-leaves-goes-to-the-graveyard"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EnchantedPlayerIsController, "gx-core::trigger"),
    (M::CurseStaysAfterPlayerLeaves, "gx-view::sba_cand"),
];
