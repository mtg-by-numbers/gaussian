// group: AttackedPlayers + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::attacked_players`: wrong compiles of "for each player being
//! attacked" (CR 508.1b, 506.4c), each behind a `gx-compile` toggle ([`toggle`]).

group! {
    AttackedPlayers;
    /// A player whose planeswalker is attacked counts as being attacked (CR 508.1b, 506.4c).
    PermanentsOfTheirsCount,
    /// Every player counts as being attacked once one of them is (CR 508.1b).
    EveryPlayerIsAttacked,
}

/// The toggle name each variant turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    Some(match m {
        M::PermanentsOfTheirsCount => "attacked-player-counts-their-permanents",
        M::EveryPlayerIsAttacked => "attacked-player-is-every-player",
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
];

/// The module each variant breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PermanentsOfTheirsCount, "gx-compile::routine::guards"),
    (M::EveryPlayerIsAttacked, "gx-compile::routine::guards"),
];
