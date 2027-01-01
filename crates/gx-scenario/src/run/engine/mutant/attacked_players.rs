// group: AttackedPlayers + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::attacked_players`: wrong compiles of "for each player being
//! attacked" (CR 508.1b, 506.4c) and of "if it's attacking the player with the most life", each behind a `gx-compile` toggle ([`toggle`]).

group! {
    AttackedPlayers;
    /// A player whose planeswalker is attacked counts as being attacked (CR 508.1b, 506.4c).
    PermanentsOfTheirsCount,
    /// Every player counts as being attacked once one of them is (CR 508.1b).
    EveryPlayerIsAttacked,
    /// A creature removed from combat still attacks its defending player (CR 506.4, 508.5, 603.4).
    RemovedAttackerAttacksOn,
    /// A player who has left the game still is the one with the most life (CR 102.1, 800.4).
    DepartedPlayerHasMostLife,
}

/// The toggle name each variant turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    Some(match m {
        M::PermanentsOfTheirsCount => "attacked-player-counts-their-permanents",
        M::EveryPlayerIsAttacked => "attacked-player-is-every-player",
        M::RemovedAttackerAttacksOn => "most-life-asks-the-defending-player",
        M::DepartedPlayerHasMostLife => "most-life-counts-who-left",
    })
}

/// No variant is an engine point.
pub const POINTS: &[(M, &str)] = &[];

/// No variant is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped variants: CR ids and the scenario file stems each must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PermanentsOfTheirsCount,
        &["508.6"],
        &[
            "a-real-attack-makes-a-food-for-each-player-being-attacked",
            "a-real-spell-counts-the-players-being-attacked-as-it-resolves",
        ],
    ),
    (
        M::EveryPlayerIsAttacked,
        &["508.6"],
        &[
            "a-real-attack-makes-a-food-for-each-player-being-attacked",
            "a-real-spell-counts-the-players-being-attacked-as-it-resolves",
            "a-real-attacker-draws-for-each-player-being-attacked",
        ],
    ),
    (
        M::RemovedAttackerAttacksOn,
        &["506.4"],
        &["a-real-attacker-removed-from-combat-attacks-no-richest-player"],
    ),
    (
        M::DepartedPlayerHasMostLife,
        &["800.4"],
        &["a-real-attacker-of-a-player-who-left-attacks-no-richest-player"],
    ),
];

/// The module each variant breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PermanentsOfTheirsCount, "gx-compile::routine::guards"),
    (M::EveryPlayerIsAttacked, "gx-compile::routine::guards"),
    (M::RemovedAttackerAttacksOn, "gx-compile::routine::players"),
    (M::DepartedPlayerHasMostLife, "gx-compile::routine::players"),
];
